//! Card reader core: owns the ST25R300 (`NFC`), brings it up in `nfc_task`, then polls for one
//! NFC-A card and keeps it activated. The PC/SC side (ATR, APDUs) is in `pcsc`.

pub mod isodep;
pub mod pcsc;
pub mod emulate;
pub mod wake;

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering, Ordering::Relaxed};
use defmt::{error, info, warn};
use embassy_sync::blocking_mutex::raw::ThreadModeRawMutex;
use embassy_sync::mutex::Mutex;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Instant, Timer};

use crate::board::NfcPins;
use crate::st25r300::{Error, St25r300, WuReading};
use isodep::IsoDep;

pub static NFC: Mutex<ThreadModeRawMutex, Option<St25r300>> = Mutex::new(None);

/// Auto-poll for CCID. Off hands the reader to the console's manual commands.
pub static POLLING: AtomicBool = AtomicBool::new(true);

/// Card arrived (true) or left (false); the CCID interrupt endpoint reports it to the host.
pub static SLOT_CHANGED: Signal<ThreadModeRawMutex, bool> = Signal::new();
/// What the host was last told. CCID and the poll loop both report through `report_slot`.
static REPORTED: AtomicBool = AtomicBool::new(false);

/// Tells the host about a change of slot state; false if nothing changed.
pub fn report_slot(card: Option<&Card>) -> bool {
    let present = card.is_some();
    if REPORTED.swap(present, Relaxed) == present {
        return false;
    }
    match card {
        Some(c) => {
            info!("card in: SAK {=u8:#x} UID {=[u8]:x}", c.sak, c.uid());
            crate::diag::trace::card(true, c.sak, c.uid());
        }
        None => {
            info!("card out");
            crate::diag::trace::card(false, 0, &[]);
        }
    }
    SLOT_CHANGED.signal(present);
    true
}

/// Times the poll loop found the chip reset (or never set up) and ran `init` again.
pub static REINITS: AtomicU32 = AtomicU32::new(0);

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
            crate::system::watchdog::alive();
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
    // A random UID (4 bytes, 0x08 first) changes on every field cycle, so any random one passes.
    let random = |c: &Card| c.uid().len() == 4 && c.uid()[0] == 0x08;
    match activate(chip).await {
        Some(c) if c.uid() == card.uid() || (random(&c) && random(card)) => {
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

/// Owns the RF while POLLING is on: finds a card, then checks it is still there. With no card and
/// `wake::ENABLED`, the chip sleeps in wake-up mode and is only polled when it wakes (or every 30 s).
pub async fn poll_loop() -> ! {
    let mut wu_gen = 0u32;
    let mut last_poll = Instant::now();
    // Calibrate only when needed: a calibration taken while a hand moves can pin the ADC at a rail.
    let (mut need_cal, mut ref_checked, mut pinned) = (true, true, false);
    let mut wu_started = Instant::now();
    let mut settling = false; // on the fast averaging weight
    let mut parked = false;
    // Health check: every 2 s with no card; a failed init retries after 1, 2, 4 ... 30 s.
    let (mut health_due, mut backoff) = (Instant::now(), Duration::from_secs(1));
    loop {
        Timer::after_millis(if wake::ACTIVE.load(Relaxed) { 50 } else { 250 }).await;
        crate::system::watchdog::alive();
        let mut card = CARD.lock().await;
        let asleep = crate::system::power::asleep();
        if !POLLING.load(Ordering::Relaxed) || emulate::ENABLED.load(Relaxed) || asleep {
            if card.take().is_some() {
                report_slot(None);
            }
            need_cal = true; // console commands may reset the chip or run Calibrate WU
            let stop_wu = wake::ACTIVE.swap(false, Relaxed);
            if stop_wu || (asleep && !parked) {
                if let Some(chip) = NFC.lock().await.as_mut() {
                    let _ = chip.wu_stop().await;
                    if asleep {
                        chip.power_down().await;
                        parked = true;
                        info!("host asleep: ST25R300 powered down");
                    }
                }
            }
            if !asleep {
                parked = false;
            }
            continue;
        }
        parked = false;
        let mut nfc = NFC.lock().await;
        let Some(chip) = nfc.as_mut() else { continue };
        if card.is_none() && !chip.wu_active() && Instant::now() >= health_due {
            if chip.healthy().await {
                (health_due, backoff) = (Instant::now() + Duration::from_secs(2), Duration::from_secs(1));
            } else {
                warn!("ST25R300 is not set up (reset or failed init): init again");
                match chip.init().await {
                    Ok(_) => {
                        REINITS.fetch_add(1, Relaxed);
                        need_cal = true;
                        (health_due, backoff) = (Instant::now() + Duration::from_secs(2), Duration::from_secs(1));
                    }
                    Err(e) => {
                        error!("ST25R300 init failed: {}", e);
                        health_due = Instant::now() + backoff;
                        backoff = (backoff * 2).min(Duration::from_secs(30));
                    }
                }
                continue;
            }
        }
        let is_present = match card.as_mut() {
            // two misses in a row before declaring it gone: a lost frame must not end the host's session
            Some(c) => present(chip, c).await || present(chip, c).await,
            None => {
                let use_wu = wake::ENABLED.load(Relaxed) && !crate::diag::antenna::holding_field();
                let mut woke = false;
                if use_wu && chip.wu_active() && wake::GEN.load(Relaxed) == wu_gen {
                    if !ref_checked && wu_started.elapsed() >= Duration::from_millis(200) {
                        let mut r = chip.wu_peek().await;
                        if r.i_ref != 0 || r.q_ref != 0 {
                            ref_checked = true;
                            pinned = r.i_ref.unsigned_abs() >= wake::PINNED || r.q_ref.unsigned_abs() >= wake::PINNED;
                            need_cal |= pinned;
                            r.irqs = u8::from(pinned);
                            crate::diag::trace::wake(crate::diag::trace::wake_kind::REF, &r);
                        }
                    }
                    if let Some(r) = chip.wu_check().await {
                        crate::diag::trace::wake(crate::diag::trace::wake_kind::EVENT, &r);
                        woke = r.woke();
                    }
                    let fallback = if pinned { Duration::from_millis(wake::PINNED_FALLBACK_MS) } else { Duration::from_secs(wake::FALLBACK_SECS) };
                    if !woke && last_poll.elapsed() < fallback {
                        if settling && wu_started.elapsed() >= Duration::from_millis(wake::SETTLE_MS) {
                            chip.wu_set_aaw(wake::config().aaw).await;
                            settling = false;
                        }
                        continue; // still asleep, nothing moved
                    }
                }
                if !chip.field_is_on().await {
                    // field_on leaves WU first
                    if chip.field_on().await.is_err() {
                        wake::ACTIVE.store(false, Relaxed);
                        continue; // another reader's field is up; try again next round
                    }
                    chip.nfca_mode().await;
                }
                last_poll = Instant::now();
                *card = activate(chip).await;
                if woke {
                    wake::WAKES.fetch_add(1, Relaxed);
                    if card.is_none() {
                        wake::EMPTY_WAKES.fetch_add(1, Relaxed);
                    }
                }
                if card.is_none() && use_wu {
                    // Back to sleep with a fresh reference, so whatever is there now is "nothing moved".
                    chip.field_off().await;
                    wu_gen = wake::GEN.load(Relaxed);
                    let mut c = wake::config();
                    c.aaw = wake::SETTLE_AAW;
                    // The antenna monitor's Calibrate WU overwrites the stored calibration.
                    c.keep_cal = !need_cal && !crate::diag::antenna::running();
                    chip.wu_start(c).await;
                    if !c.keep_cal {
                        need_cal = false;
                        wake::RECALS.fetch_add(1, Relaxed);
                    }
                    (wu_started, ref_checked, pinned, settling) = (Instant::now(), false, false, true);
                    let mut r = WuReading::default();
                    r.irqs = u8::from(c.keep_cal);
                    crate::diag::trace::wake(crate::diag::trace::wake_kind::START, &r);
                }
                card.is_some()
            }
        };
        wake::ACTIVE.store(chip.wu_active(), Relaxed);
        if !is_present {
            *card = None;
            if !crate::diag::antenna::holding_field() && !chip.wu_active() {
                chip.field_off().await;
            }
        }
        report_slot(card.as_ref());
    }
}
