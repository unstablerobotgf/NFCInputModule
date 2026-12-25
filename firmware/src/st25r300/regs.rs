//! Register addresses, bit fields, direct commands, IRQ bits and diagnostic selectors (DS14655 Rev 2).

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
    pub const RX_ANA1: u8 = 0x09; // gain_boost b2 (on during WU, RFAL WAKEUP_ON)
    pub const CE_TX_MOD1: u8 = 0x06; // cem_res 7:4 (modulated), ce_res 3:0 (unmodulated)
    pub const RX_ANA4: u8 = 0x0C; // en_phase_deadzone b7, en_rect_cor b6
    pub const CORR2: u8 = 0x0F;
    pub const CE_CONFIG1: u8 = 0x1C;
    pub const CE_CONFIG2: u8 = 0x1D; // nfc_id b0: 7-byte UID
    pub const CE_STATUS1: u8 = 0x45; // ce_state 3:0
    pub const EFD_THRESHOLD: u8 = 0x57;
    pub const WU_CONF1: u8 = 0x27; // wut 7:4
    pub const WU_CONF2: u8 = 0x28; // wut_cal b6, weak_disch b3, tagdet_len 1:0
    pub const WU_CONF3: u8 = 0x29; // skip_recal b7, skip_cal b6, iq_aaref b3, td_mf b2, td_mt 1:0
    pub const WU_I_CONF: u8 = 0x2A; // i_iirqm b6, i_aaw 5:3, tdi_en 2:0
    pub const WU_Q_CONF: u8 = 0x2F;
    pub const WU_I_REF: u8 = 0x2E;
    pub const WU_Q_REF: u8 = 0x33;
    pub const WU_STATUS: u8 = 0x47; // q_tdi 6:4, i_tdi 2:0 (above / inside / below)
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
    pub const CE_EN: u8 = 1 << 2;
    pub const WU_EN: u8 = 1 << 0; // wake-up mode, entered from power-down (en = 0)
}

pub mod spi_op {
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
    pub const UNMASK_RECEIVE_DATA: u8 = 0x72; // RFAL st25r500.h (the DS command table is misaligned here)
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
    pub const NFCT: u32 = 1 << 8;
    pub const CE_SC: u32 = 1 << 10;
    pub const EON: u32 = 1 << 21;
    pub const EOF: u32 = 1 << 22;
    pub const WUT: u32 = 1 << 17;
    pub const WUI: u32 = 1 << 18;
    pub const WUQ: u32 = 1 << 19;
    pub const DCT: u32 = 1 << 20;
    pub const WUTME: u32 = 1 << 23; // after every WU measurement
    pub const WU_ALL: u32 = WUT | WUI | WUQ | WUTME;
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

pub const OSC_OK: u8 = 1 << 4;
pub const AGD_OK: u8 = 1 << 5;
