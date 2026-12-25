//! CCID smartcard reader: answers PC_to_RDR messages from the reader core and reports card arrival/removal.

use core::pin::pin;

use defmt::{info, warn};
use embassy_futures::select::{Either, select};
use embassy_stm32::usb::Driver;
use embassy_stm32::peripherals;
use embassy_time::{Duration, Timer};

use crate::usb::ccid_class::*;
use crate::reader::NFC;
use crate::reader::{self, CARD, Card, SLOT_CHANGED};

pub type UsbDriver = Driver<'static, peripherals::USB_OTG_FS>;

/// Short-APDU contactless reader, modelled on the uTrust 3720 / OMNIKEY 5022 descriptors.
pub fn config() -> Config<'static> {
    Config {
        max_slot_index: 0,
        voltage_support: 0x07,
        protocols: 0x03, // T=0 and T=1; PC/SC treats contactless cards as T=1
        default_clock_khz: 4000,
        max_clock_khz: 4000,
        default_data_rate_bps: 10752,
        max_data_rate_bps: 10752,
        max_ifsd: 254,
        // auto: conf from ATR 0x02, voltage 0x08, clock 0x10, baud 0x20, PPS 0x80, IFSD 0x400; short APDU 0x20000
        features: 0x0002_04BA,
        max_message_length: MAX_MESSAGE_LEN as u32,
        class_get_response: 0xFF,
        class_envelope: 0xFF,
        max_busy_slots: 1,
        interrupt_endpoint: Some((8, 16)),
        interface_name: Some("NFC Input Module CCID"),
    }
}

/// T=1 parameters for GetParameters: Fi/Di 11, CRC off, guard 0, BWI 4 / CWI 13, no clock stop, IFSC 254, NAD 0.
const T1_PARAMS: [u8; 7] = [0x11, 0x10, 0x00, 0x4D, 0x00, 0xFE, 0x00];

fn icc_status(card: &Option<Card>) -> u8 {
    match card {
        None => ICC_ABSENT,
        Some(c) if c.powered => ICC_ACTIVE,
        Some(_) => ICC_INACTIVE,
    }
}

#[embassy_executor::task]
pub async fn ccid_task(mut rx: CcidReader<'static, UsbDriver>, mut tx: CcidWriter<'static, UsbDriver>) -> ! {
    let mut buf = [0u8; MAX_MESSAGE_LEN];
    loop {
        rx.wait_connection().await;
        info!("CCID connected");
        loop {
            let cmd = match rx.read_command(&mut buf).await {
                Ok(c) => c,
                Err(_) => break, // bus reset or unconfigured: wait for the host again
            };
            crate::diag::trace::ccid(0, cmd.message_type, cmd.slot, cmd.seq, cmd.specific, cmd.payload);
            if handle(&cmd, &mut tx).await.is_err() {
                break;
            }
        }
        warn!("CCID disconnected");
    }
}

async fn handle(cmd: &Command<'_>, tx: &mut CcidWriter<'static, UsbDriver>) -> Result<(), embassy_usb::driver::EndpointError> {
    let (slot, seq) = (cmd.slot, cmd.seq);
    // Every reply type, for the errors below that must still use the right message type.
    let reply_type = match cmd.message_type {
        PC_TO_RDR_ICC_POWER_ON | PC_TO_RDR_XFR_BLOCK | PC_TO_RDR_SECURE => RDR_TO_PC_DATA_BLOCK,
        PC_TO_RDR_GET_PARAMETERS | PC_TO_RDR_RESET_PARAMETERS | PC_TO_RDR_SET_PARAMETERS => RDR_TO_PC_PARAMETERS,
        PC_TO_RDR_ESCAPE => RDR_TO_PC_ESCAPE,
        PC_TO_RDR_SET_DATA_RATE_AND_CLOCK => RDR_TO_PC_DATA_RATE_AND_CLOCK,
        _ => RDR_TO_PC_SLOT_STATUS,
    };
    let mut card = CARD.lock().await;
    let st = icc_status(&card);
    if cmd.overrun {
        return tx.send(reply_type, slot, seq, CMD_FAILED | st, ERR_BAD_LENGTH, 0, &[]).await;
    }
    if slot != 0 {
        return tx.send(reply_type, slot, seq, CMD_FAILED | st, ERR_BAD_SLOT, 0, &[]).await;
    }

    match cmd.message_type {
        PC_TO_RDR_GET_SLOT_STATUS | PC_TO_RDR_ABORT => tx.send_slot_status(slot, seq, st, 0, 0).await,

        PC_TO_RDR_ICC_POWER_ON => {
            let Some(c) = card.as_mut() else {
                return tx.send_data_block(slot, seq, CMD_FAILED | ICC_ABSENT, ERR_ICC_MUTE, &[]).await;
            };
            // A card the host already talked to gets a field-cycle reset, like a contact warm reset.
            if c.dirty {
                let mut nfc = NFC.lock().await;
                let ok = match nfc.as_mut() {
                    Some(chip) => reader::reset(chip, c).await,
                    None => false,
                };
                if !ok {
                    *card = None;
                    reader::report_slot(None);
                    return tx.send_data_block(slot, seq, CMD_FAILED | ICC_ABSENT, ERR_ICC_MUTE, &[]).await;
                }
            }
            let mut atr = [0u8; 33];
            let n = reader::pcsc::atr(c, &mut atr);
            c.powered = true;
            c.dirty = false;
            info!("IccPowerOn: ATR {=[u8]:x}", atr[..n]);
            tx.send_data_block(slot, seq, ICC_ACTIVE, 0, &atr[..n]).await
        }

        PC_TO_RDR_ICC_POWER_OFF => {
            if let Some(c) = card.as_mut() {
                c.powered = false;
            }
            tx.send_slot_status(slot, seq, icc_status(&card), 0, 0).await
        }

        PC_TO_RDR_XFR_BLOCK => {
            let Some(c) = card.as_mut().filter(|c| c.powered) else {
                return tx.send_data_block(slot, seq, CMD_FAILED | st, ERR_ICC_MUTE, &[]).await;
            };
            let mut nfc = NFC.lock().await;
            let Some(chip) = nfc.as_mut() else {
                return tx.send_data_block(slot, seq, CMD_FAILED | ICC_ACTIVE, ERR_HW_ERROR, &[]).await;
            };
            let mut resp = [0u8; MAX_APDU_LEN];
            // Long card waits (S(WTX), chained frames) get a time-extension message every second.
            let r = {
                let mut work = pin!(reader::pcsc::xfr(chip, c, cmd.payload, &mut resp));
                loop {
                    match select(&mut work, Timer::after(Duration::from_secs(1))).await {
                        Either::First(r) => break r,
                        Either::Second(()) => {
                            if let Err(e) = tx.send_data_block(slot, seq, CMD_TIME_EXTENSION | ICC_ACTIVE, 1, &[]).await {
                                // Finish the exchange first: dropping it here strands the chip and block number.
                                let _ = work.await;
                                return Err(e);
                            }
                        }
                    }
                }
            };
            match r {
                Ok(n) => tx.send_data_block(slot, seq, ICC_ACTIVE, 0, &resp[..n]).await,
                Err(reader::pcsc::XfrError::Mute) => tx.send_data_block(slot, seq, CMD_FAILED | ICC_ACTIVE, ERR_ICC_MUTE, &[]).await,
            }
        }

        // Contactless parameters are fixed: report T=1 and accept whatever the host sets.
        PC_TO_RDR_GET_PARAMETERS | PC_TO_RDR_RESET_PARAMETERS | PC_TO_RDR_SET_PARAMETERS => {
            tx.send_parameters(slot, seq, st, 0, 0x01, &T1_PARAMS).await
        }

        _ => tx.send(reply_type, slot, seq, CMD_FAILED | st, ERR_CMD_NOT_SUPPORTED, 0, &[]).await,
    }
}

/// Reports card arrival and removal on the interrupt endpoint.
#[embassy_executor::task]
pub async fn notify_task(mut n: CcidNotifier<'static, UsbDriver>) -> ! {
    loop {
        n.wait_connection().await;
        // After SET_CONFIGURATION the host assumes an empty slot, so report a card that is already there.
        if CARD.lock().await.is_some() && n.notify_slot_change(0, true).await.is_err() {
            continue;
        }
        loop {
            let present = SLOT_CHANGED.wait().await;
            if n.notify_slot_change(0, present).await.is_err() {
                break;
            }
        }
    }
}
