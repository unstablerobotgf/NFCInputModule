//! NFC-A card emulation: passive load modulation by switching the driver impedance (CE_TX_MOD1:
//! cem_res while modulated, ce_res otherwise). The chip answers anticollision, RATS and DESELECT
//! from CE memory by itself; every other frame comes to the MCU (I_rxe). DS14655 5.6, RFAL rfalListen*.

use super::*;

/// What the chip answers with by itself.
#[derive(Debug, Format, Clone, Copy)]
pub struct CeConfig {
    /// 4 or 7 bytes used (CE_CONFIG2 nfc_id); 10-byte UIDs aren't supported in CE.
    pub uid: [u8; 7],
    pub uid_len: u8,
    pub atqa: [u8; 2],
    /// Final SAK; 0x20 = ISO-DEP.
    pub sak: u8,
    /// ATS including TL; at most 20 bytes (CE memory 11..31).
    pub ats: [u8; 20],
}

impl CeConfig {
    /// Random-UID style (0x08 ...), ISO-DEP, FSCI 5 (64 B), FWI 8 (77 ms), no CID/NAD.
    pub const DEFAULT: Self = Self {
        uid: [0x08, 0x4E, 0x46, 0x43, 0, 0, 0],
        uid_len: 4,
        atqa: [0x04, 0x00],
        sak: 0x20,
        ats: [0x05, 0x75, 0x00, 0x80, 0x00, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    };
}

/// CE_STATUS1 ce_state codes.
pub mod state {
    pub const POWER_OFF: u8 = 0x0;
    pub const IDLE: u8 = 0x1;
    pub const READY_A: u8 = 0x2;
    pub const ACTIVE_A: u8 = 0x5;
    pub const CARD_EMU_4A: u8 = 0x6;
    pub const SLEEP_A: u8 = 0x9;
    pub fn name(s: u8) -> &'static str {
        match s & 0x0F {
            0x0 => "power off",
            0x1 => "idle",
            0x2 | 0x3 | 0xA | 0xB => "ready",
            0x5 | 0xD => "active",
            0x6 => "card emu 4A",
            0x9 => "sleep",
            0xF => "CE-F",
            _ => "?",
        }
    }
}

/// What one `ce_poll` saw.
#[derive(Debug, Format, Clone, Copy, Default)]
pub struct CeEvents {
    /// Some(true) field appeared, Some(false) field went away.
    pub field: Option<bool>,
    /// New ce_state after an I_ce_sc.
    pub state: Option<u8>,
    /// A frame for the MCU is in the buffer: its length without the CRC.
    pub frame: Option<usize>,
    /// A broken frame (STATUS_STATIC3).
    pub rx_err: Option<u8>,
}

/// STATUS1: external field above the activation threshold.
const EFD_OUT: u8 = 1 << 1;

const CE_IRQS: u32 = irq::EON | irq::EOF | irq::CE_SC | irq::RXE_CEA | irq::NFCT | irq::RXS | irq::RXE | irq::RX_ERR | irq::TXE;

impl St25r300 {
    pub fn ce_active(&self) -> bool {
        self.ce
    }

    /// Field off, load CE memory and the automatic-response config, then wait for a field in power-down
    /// (ce_en only). Like RFAL, the host confirms each field with en + rx_en (DS 5.14.1).
    pub async fn ce_start(&mut self, c: &CeConfig) -> Result<(), Error> {
        self.wu_stop().await?;
        self.field_off().await;
        self.osc_on().await?;
        self.command(cmd::STOP).await;
        let seven = c.uid_len == 7;
        self.modify(reg::CE_CONFIG2, 0x01, u8::from(seven)).await;
        // CE memory (DS Table 3): NFCID1 0..7, SENS_RES 7..9, SEL_RES CL1 9, CL2 10, ATS 11..31.
        let mut m = [0u8; 31];
        m[..7].copy_from_slice(&c.uid);
        m[7..9].copy_from_slice(&c.atqa);
        (m[9], m[10]) = if seven { (c.sak | 0x04, c.sak) } else { (c.sak, c.sak) };
        m[11..].copy_from_slice(&c.ats);
        self.write_regs(reg::CEM_A, &m).await;
        // ce_signal_all, en_other_idle, en_dsl_a, en_ce4a, en_106_ac_a
        self.modify(reg::CE_CONFIG1, 0x3F, 0x20 | 0x10 | 0x08 | 0x04 | 0x01).await;
        self.modify(reg::PROTOCOL_TX1, 0xE0, 0x60).await; // a_tx_par, tx_crc
        self.modify(reg::PROTOCOL_RX1, 0x0C, 0x0C).await; // a_rx_par, rx_crc
        // RFAL LISTEN_ON analog config
        self.write_reg(reg::CORR2, 0x5A).await;
        self.modify(reg::RX_ANA4, 0xC0, 0x80).await; // en_phase_deadzone on, en_rect_cor off
        self.write_reg(reg::EFD_THRESHOLD, 0x89).await; // on 25 mVp, off 12.5 mVp
        self.write_reg(reg::PROTOCOL, 0x01).await; // om: NFC-A 106 listen
        self.disable_irq(irq::ALL).await;
        self.clear_irqs().await;
        self.enable_irq(CE_IRQS).await;
        self.modify(reg::OPERATION, op::TX_EN | op::WU_EN | op::VDDDR_EN, 0).await;
        self.modify(reg::OPERATION, op::CE_EN | op::RX_EN, op::CE_EN | op::RX_EN).await;
        self.command(cmd::STOP).await;
        self.seen = 0;
        self.ce = true;
        if self.read_reg(reg::STATUS1).await & EFD_OUT != 0 {
            self.ce_field_on().await
        } else {
            self.ce_field_off().await;
            Ok(())
        }
    }

    /// A field appeared: confirm the chip's temporary oscillator and receiver enable, then listen.
    async fn ce_field_on(&mut self) -> Result<(), Error> {
        self.modify(reg::OPERATION, op::EN | op::RX_EN, op::EN | op::RX_EN).await;
        let mut r = Ok(());
        if self.read_reg(reg::STATUS1).await & (OSC_OK | AGD_OK) != OSC_OK | AGD_OK {
            self.enable_irq(irq::OSC).await;
            r = self.wait_irq(irq::OSC, Duration::from_millis(5)).await.map(|_| ());
            self.disable_irq(irq::OSC).await;
        }
        self.ce_rx_ready().await;
        r
    }

    /// No field: back to the power-down wait (RFAL POWER_OFF), automatic anticollision re-armed.
    async fn ce_field_off(&mut self) {
        self.modify(reg::OPERATION, op::TX_EN | op::RX_EN | op::EN, 0).await;
        self.modify(reg::CE_CONFIG1, 0x01, 0x01).await;
    }

    /// Back to reader-ready: callers re-run `nfca_mode` after `field_on` as usual.
    /// Like `wu_stop`, turns the oscillator back on: CE waits for a field in power-down (en = 0).
    pub async fn ce_stop(&mut self) -> Result<(), Error> {
        if !self.ce {
            return Ok(());
        }
        self.ce = false;
        self.modify(reg::OPERATION, op::CE_EN | op::RX_EN | op::TX_EN, 0).await;
        self.modify(reg::CE_CONFIG1, 0x03, 0).await; // no automatic responses in reader mode
        self.modify(reg::RX_ANA4, 0xC0, 0).await;
        self.disable_irq(CE_IRQS).await;
        self.command(cmd::STOP).await;
        self.pending = 0;
        self.osc_on().await
    }

    /// Empty the FIFO and re-enable the receiver.
    async fn ce_rx_ready(&mut self) {
        self.command(cmd::CLEAR_FIFO).await;
        self.command(cmd::UNMASK_RECEIVE_DATA).await;
    }

    pub async fn ce_state(&mut self) -> u8 {
        self.read_reg(reg::CE_STATUS1).await & 0x0F
    }

    /// Wait up to `timeout` for CE events; a frame for the MCU lands in `rx` (CRC stripped).
    pub async fn ce_poll(&mut self, rx: &mut [u8], timeout: Duration) -> CeEvents {
        let mut ev = CeEvents::default();
        let Ok(hit) = self.wait_irq(irq::EON | irq::EOF | irq::CE_SC | irq::RXE | irq::RX_ERR, timeout).await else {
            return ev;
        };
        if hit & irq::EOF != 0 {
            ev.field = Some(false);
            self.ce_field_off().await;
        }
        // Both can be pending after a short gap; the field detector says which is current.
        if hit & irq::EON != 0 && self.read_reg(reg::STATUS1).await & EFD_OUT != 0 {
            ev.field = Some(true);
            let _ = self.ce_field_on().await;
        }
        if hit & irq::CE_SC != 0 {
            ev.state = Some(self.ce_state().await);
        }
        if hit & irq::RX_ERR != 0 {
            ev.rx_err = Some(self.read_reg(reg::STATUS_STATIC3).await);
            self.ce_rx_ready().await;
        } else if hit & irq::RXE != 0 {
            let mut st = [0u8; 2];
            self.read_regs(reg::FIFO_STATUS1, &mut st).await;
            let n = usize::from(st[0]) | (usize::from(st[1] >> 6) & 1) << 8;
            let take = n.min(rx.len());
            self.fifo_read(&mut rx[..take]).await;
            // RFAL strips the two CRC bytes the chip leaves in the FIFO.
            ev.frame = Some(take.saturating_sub(2));
        }
        self.pending &= !(irq::RXS | irq::RXE_CEA | irq::NFCT | irq::TXE);
        ev
    }

    /// Send a response frame; the chip adds parity and CRC.
    pub async fn ce_send(&mut self, data: &[u8]) -> Result<(), Error> {
        self.command(cmd::CLEAR_FIFO).await;
        self.write_regs(reg::TX_FRAME1, &((data.len() as u16) << 3).to_be_bytes()).await;
        self.fifo_load(data).await;
        self.pending &= !irq::TXE;
        self.command(cmd::TRANSMIT).await;
        self.wait_irq(irq::TXE, Duration::from_millis(20)).await.map(|_| ())
    }
}
