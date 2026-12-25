//! Antenna monitor: samples I/Q, driver current and supply rails on a timer and streams them as
//! `ty::ANTENNA` events. Runs only while a host has set a period and enabled `cat::ANTENNA`.

use core::sync::atomic::{AtomicBool, AtomicU16, AtomicU8, Ordering::Relaxed};

use embassy_time::Timer;

use crate::reader::NFC;
use crate::st25r300::{diag, reg};
use crate::diag::trace::{self, cat, ty};

/// Sample period in ms; 0 = off.
pub static PERIOD_MS: AtomicU16 = AtomicU16::new(0);
/// Ask the poll loop to keep the field up between cards, so the antenna can be watched with nothing on it.
pub static HOLD_FIELD: AtomicBool = AtomicBool::new(false);

pub const MIN_PERIOD_MS: u16 = 5;
/// Fine mode: Calibrate WU every sample and report its 9-bit result (RFAL st25r500MeasureIQCalib).
pub static FINE: AtomicBool = AtomicBool::new(false);
/// afe_gain_td (RX_ANA2 3:0), 3 dB steps of gain reduction; 0xFF = leave the init value.
pub static TD_GAIN: AtomicU8 = AtomicU8::new(0xFF);

pub fn running() -> bool {
    PERIOD_MS.load(Relaxed) != 0 && trace::enabled(cat::ANTENNA)
}

pub fn holding_field() -> bool {
    HOLD_FIELD.load(Relaxed) && running()
}

pub mod flag {
    pub const FIELD_ON: u8 = 1 << 0;
    pub const IQ_OK: u8 = 1 << 1;
    pub const RAILS_OK: u8 = 1 << 2;
    pub const FINE: u8 = 1 << 3;
}

/// Event payload: `[t u32][flags][i i16][q i16][ana_display1][I_VDD_DR 0.1 mA u16][VDD_DR mV u16][VDD_TX mV u16][afe_gain_td]`.
#[embassy_executor::task]
pub async fn monitor_task() -> ! {
    loop {
        let period = PERIOD_MS.load(Relaxed);
        Timer::after_millis(if period == 0 { 100 } else { u64::from(period.max(MIN_PERIOD_MS)) }).await;
        if !running() || crate::system::power::asleep() {
            continue;
        }
        let mut nfc = NFC.lock().await;
        let Some(chip) = nfc.as_mut() else { continue };
        if chip.wu_active() || chip.ce_active() {
            continue; // measuring would wake it; WAKE events cover this state
        }
        let t = trace::now_us();
        let mut flags = 0u8;
        let (mut i, mut q, mut d1) = (0i16, 0i16, 0u8);
        let (mut i_dr, mut vdd_dr, mut vdd_tx) = (0u16, 0u16, 0u16);
        let field = chip.field_is_on().await;
        if field {
            flags |= flag::FIELD_ON;
            let g = TD_GAIN.swap(0xFF, Relaxed);
            if g != 0xFF {
                chip.modify(reg::RX_ANA2, 0x0F, g & 0x0F).await;
            }
            let r = if FINE.load(Relaxed) {
                flags |= flag::FINE;
                chip.measure_iq().await
            } else {
                chip.measure_iq_adc().await.map(|(a, b)| (i16::from(a), i16::from(b)))
            };
            if let Ok((a, b)) = r {
                (i, q) = (a, b);
                flags |= flag::IQ_OK;
            }
            d1 = chip.read_reg(reg::ANA_DISPLAY1).await;
        }
        // Rails work with the field off too; I_VDD_DR then reads the idle driver bias.
        let mut out = [0u8; 12];
        if let Ok(n) = chip.diag_list(&[diag::I_VDD_DR, diag::VDD_DR, diag::VDD_TX], &mut out).await {
            if n >= 12 {
                flags |= flag::RAILS_OK;
                for g in out.chunks_exact(4) {
                    let code = (u16::from(g[1]) << 8 | u16::from(g[2])) & 0x1FF;
                    match g[0] {
                        diag::I_VDD_DR => i_dr = code * 32,               // 3.2 mA/LSB
                        diag::VDD_DR => vdd_dr = (u32::from(code) * 117 / 10) as u16, // 11.7 mV/LSB
                        diag::VDD_TX => vdd_tx = (u32::from(code) * 117 / 10) as u16,
                        _ => flags &= !flag::RAILS_OK,
                    }
                }
            }
        }
        let gain = chip.read_reg(reg::RX_ANA2).await & 0x0F;
        drop(nfc);
        trace::push(
            ty::ANTENNA,
            &[&t.to_le_bytes(), &[flags], &i.to_le_bytes(), &q.to_le_bytes(), &[d1], &i_dr.to_le_bytes(), &vdd_dr.to_le_bytes(), &vdd_tx.to_le_bytes(), &[gain]],
        );
    }
}
