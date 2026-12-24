//! Card reader core: owns the ST25R300 (`NFC`), brings it up in `nfc_task`, then polls for one
//! NFC-A card and keeps it activated. The PC/SC side (ATR, APDUs) is in `pcsc`.

pub mod isodep;
pub mod pcsc;

use core::sync::atomic::{AtomicBool, Ordering};
use defmt::{error, info};
use embassy_sync::blocking_mutex::raw::ThreadModeRawMutex;
use embassy_sync::mutex::Mutex;
use embassy_sync::signal::Signal;
use embassy_time::Timer;

use crate::board::NfcPins;
use crate::st25r300::{Error, St25r300};
use isodep::IsoDep;

pub static NFC: Mutex<ThreadModeRawMutex, Option<St25r300>> = Mutex::new(None);

/// Auto-poll for CCID. Off hands the reader to the console's manual commands.
pub static POLLING: AtomicBool = AtomicBool::new(true);

/// Card arrived (true) or left (false); the CCID interrupt endpoint reports it to the host.
pub static SLOT_CHANGED: Signal<ThreadModeRawMutex, bool> = Signal::new();

/// The active card. Lock order is always CARD, then NFC.
pub static CARD: Mutex<ThreadModeRawMutex, Option<Card>> = Mutex::new(None);

pub enum Kind {
    Iso4(IsoDep),
    /// No ISO-DEP (MIFARE Ultralight/NTAG/Classic): only pseudo-APDUs work.
    Storage,
}

pub struct Card {
    pub uid: [u8; 10],
    pub uid_len: usize,
    pub sak: u8,
    pub kind: Kind,
    /// Host has powered it (IccPowerOn) and not yet powered it off.
    pub powered: bool,
    /// Commands have run since activation, so a fresh IccPowerOn must reset the card.
    pub dirty: bool,
}

impl Card {
    pub fn uid(&self) -> &[u8] {
        &self.uid[..self.uid_len]
    }
}

#[embassy_executor::task]
pub async fn nfc_task(pins: NfcPins) -> ! {
    let mut chip = St25r300::new(pins);
    // After two crashes in a row, wait for a stable minute (main clears the streak) before touching
    // the chip, so a fault in bring-up becomes a slow retry instead of a reboot loop.
    if crate::system::crash::streak() >= 2 {
        error!("crashed twice in a row; ST25R300 auto-init waits for a stable minute");
        while crate::system::crash::streak() != 0 {
            embassy_time::Timer::after_secs(1).await;
        }
    }
    match chip.init().await {
        Ok(i) => info!("ST25R300 up: id {=u8:#x} status1 {=u8:#x} regc {=u8:#x}", i.ic_id, i.status1, i.regc),
        Err(e) => error!("ST25R300 init failed: {}", e),
    }
    *NFC.lock().await = Some(chip);
    crate::reader::poll_loop().await
}

/// WUPA (twice: a card left in READY ignores one), cascade, then RATS when SAK offers ISO-DEP.
async fn activate(chip: &mut St25r300) -> Option<Card> {
    match chip.short_frame(0x52).await {
        Err(Error::NoResponse) => chip.short_frame(0x52).await.ok()?,
        r => r.ok()?,
    };
    let mut uid = [0u8; 10];
    let (uid_len, sak) = chip.select_single(&mut uid).await.ok()?;
    let kind = if sak & 0x20 != 0 { Kind::Iso4(IsoDep::activate(chip).await.ok()?) } else { Kind::Storage };
    Some(Card { uid, uid_len, sak, kind, powered: false, dirty: false })
}

/// Field cycle (resets the card to IDLE) then activate again; the card must keep its UID.
pub async fn reset(chip: &mut St25r300, card: &mut Card) -> bool {
    chip.field_off().await;
    Timer::after_millis(10).await;
    if chip.field_on().await.is_err() {
        return false;
    }
    chip.nfca_mode().await;
    match activate(chip).await {
        Some(c) if c.uid() == card.uid() => {
            *card = c;
            true
        }
        _ => false,
    }
}

/// Is the activated card still in the field? Storage cards are re-selected, which also
/// recovers them after a failed READ dropped them to IDLE.
async fn present(chip: &mut St25r300, card: &mut Card) -> bool {
    match &mut card.kind {
        Kind::Iso4(d) => d.present(chip).await,
        Kind::Storage => {
            // HLTA gets no answer by design; then WUPA wakes it from HALT.
            let _ = chip.transceive(&[0x50, 0x00], 16, true, true, &mut [0u8; 4]).await;
            let mut uid = [0u8; 10];
            let ok = match chip.short_frame(0x52).await {
                Ok(_) => matches!(chip.select_single(&mut uid).await, Ok((n, _)) if uid[..n] == *card.uid()),
                Err(_) => false,
            };
            ok
        }
    }
}

/// Owns the RF while POLLING is on: finds a card, then checks it is still there.
pub async fn poll_loop() -> ! {
    let mut was_present = false;
    loop {
        Timer::after_millis(250).await;
        let mut card = CARD.lock().await;
        if !POLLING.load(Ordering::Relaxed) {
            if card.take().is_some() {
                was_present = false;
                SLOT_CHANGED.signal(false);
            }
            continue;
        }
        let mut nfc = NFC.lock().await;
        let Some(chip) = nfc.as_mut() else { continue };
        let is_present = match card.as_mut() {
            // two misses in a row before declaring it gone: a lost frame must not end the host's session
            Some(c) => present(chip, c).await || present(chip, c).await,
            None => {
                if !chip.field_is_on().await {
                    if chip.field_on().await.is_err() {
                        continue; // another reader's field is up; try again next round
                    }
                    chip.nfca_mode().await;
                }
                *card = activate(chip).await;
                card.is_some()
            }
        };
        if !is_present {
            *card = None;
            if !crate::diag::antenna::holding_field() {
                chip.field_off().await;
            }
        }
        if is_present != was_present {
            was_present = is_present;
            match card.as_ref() {
                Some(c) => {
                    info!("card in: SAK {=u8:#x} UID {=[u8]:x}", c.sak, c.uid());
                    crate::diag::trace::card(true, c.sak, c.uid());
                }
                None => {
                    info!("card out");
                    crate::diag::trace::card(false, 0, &[]);
                }
            }
            SLOT_CHANGED.signal(is_present);
        }
    }
}
