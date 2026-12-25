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

mod init;
mod measure;
mod regs;
mod ce;
mod rf;
mod wakeup;

pub use measure::DiagRaw;
pub use ce::{state as ce_state, CeConfig};
pub use wakeup::{WuConfig, WuReading};
pub use regs::*;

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

pub struct St25r300 {
    spi: Spi<'static, Async, Master>,
    nss: Output<'static>,
    rst: Output<'static>,
    irq_pin: ExtiInput<'static, Async>,
    pending: u32,
    mask: u32, // shadow of IRQ_MASK1..3, 1 = masked
    /// Every IRQ collected since the last transceive started, for diagnosing failures.
    pub seen: u32,
    /// In wake-up mode; anything that needs the oscillator calls `wu_stop` first.
    wu: bool,
    /// In card emulation; `field_on` leaves it first.
    ce: bool,
}

/// Holds NSS low; releasing it on drop also covers a frame cancelled mid-transfer.
struct Selected<'a>(&'a mut Output<'static>);

impl<'a> Selected<'a> {
    fn new(nss: &'a mut Output<'static>) -> Self {
        nss.set_low();
        Self(nss)
    }
}

impl Drop for Selected<'_> {
    fn drop(&mut self) {
        self.0.set_high();
    }
}

impl St25r300 {
    pub fn new(p: NfcPins) -> Self {
        Self { spi: p.spi, nss: p.nss, rst: p.rst, irq_pin: p.irq, pending: 0, mask: irq::ALL, seen: 0, wu: false, ce: false }
    }

    async fn frame(&mut self, head: &[u8], tx: &[u8], rx: &mut [u8]) {
        let _selected = Selected::new(&mut self.nss);
        let _ = self.spi.write(head).await;
        if !tx.is_empty() {
            let _ = self.spi.write(tx).await;
        }
        if !rx.is_empty() {
            let _ = self.spi.read(rx).await;
        }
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
        crate::system::watchdog::alive(); // chip traffic is progress, including a slow card's time extensions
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
}
