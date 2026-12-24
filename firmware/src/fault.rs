//! Fault injection, armed over the diagnostics interface and applied in `St25r300::transceive_fwt`.
//! Odds are per 256 (255 = always). Each injection uses one of `remaining` (0 = disarmed, 0xFFFF = forever).

use core::cell::RefCell;

use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;

#[derive(Clone, Copy, Default)]
pub struct Faults {
    /// A frame the card answered is reported as NoResponse.
    pub drop_rx: u8,
    /// A CRC frame goes out with its CRC inverted (sent from software, chip CRC off).
    pub bad_crc: u8,
    /// One random bit of the frame is flipped before it goes out.
    pub flip_tx: u8,
    /// Extra wait before TRANSMIT, in microseconds (applied to every frame while armed).
    pub delay_tx_us: u16,
    pub remaining: u16,
}

impl Faults {
    pub fn to_bytes(self) -> [u8; 7] {
        let [d0, d1] = self.delay_tx_us.to_le_bytes();
        let [r0, r1] = self.remaining.to_le_bytes();
        [self.drop_rx, self.bad_crc, self.flip_tx, d0, d1, r0, r1]
    }

    pub fn from_bytes(b: &[u8; 7]) -> Self {
        Self {
            drop_rx: b[0],
            bad_crc: b[1],
            flip_tx: b[2],
            delay_tx_us: u16::from_le_bytes([b[3], b[4]]),
            remaining: u16::from_le_bytes([b[5], b[6]]),
        }
    }
}

struct State {
    f: Faults,
    rng: u32,
}

static STATE: Mutex<CriticalSectionRawMutex, RefCell<State>> =
    Mutex::new(RefCell::new(State { f: Faults { drop_rx: 0, bad_crc: 0, flip_tx: 0, delay_tx_us: 0, remaining: 0 }, rng: 0x2545_F491 }));

pub fn set(f: Faults) {
    STATE.lock(|s| s.borrow_mut().f = f);
}

pub fn get() -> Faults {
    STATE.lock(|s| s.borrow().f)
}

impl State {
    fn rand(&mut self) -> u32 {
        // xorshift32: plenty for picking which frame and bit to hit
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        x
    }

    /// True if a fault with these odds fires now; spends one injection.
    fn roll(&mut self, odds: u8) -> bool {
        if self.f.remaining == 0 || odds == 0 || (odds != 255 && (self.rand() as u8) >= odds) {
            return false;
        }
        if self.f.remaining != 0xFFFF {
            self.f.remaining -= 1;
        }
        true
    }
}

pub struct TxPlan {
    pub delay_us: u16,
    /// (byte, bit) to flip.
    pub flip: Option<(usize, u8)>,
    pub bad_crc: bool,
}

/// Decide what to do to the next frame. `bits` is the frame length; CRC faults only hit whole-byte CRC frames.
pub fn plan_tx(len: usize, bits: u16, crc: bool) -> TxPlan {
    STATE.lock(|s| {
        let s = &mut *s.borrow_mut();
        let delay_us = if s.f.remaining != 0 { s.f.delay_tx_us } else { 0 };
        let flip = (bits > 0 && s.f.flip_tx != 0 && s.roll(s.f.flip_tx)).then(|| {
            let bit = (s.rand() % u32::from(bits)) as usize;
            (bit / 8, (bit % 8) as u8)
        });
        let bad_crc = crc && bits % 8 == 0 && len + 2 <= 256 && s.f.bad_crc != 0 && s.roll(s.f.bad_crc);
        TxPlan { delay_us, flip, bad_crc }
    })
}

pub fn drop_rx() -> bool {
    STATE.lock(|s| {
        let s = &mut *s.borrow_mut();
        s.f.drop_rx != 0 && s.roll(s.f.drop_rx)
    })
}

/// ISO 14443-A CRC_A (initial 0x6363), low byte first.
pub fn crc_a(data: &[u8]) -> [u8; 2] {
    let mut c: u16 = 0x6363;
    for &b in data {
        let mut x = b ^ (c as u8);
        x ^= x << 4;
        c = (c >> 8) ^ (u16::from(x) << 8) ^ (u16::from(x) << 3) ^ (u16::from(x) >> 4);
    }
    c.to_le_bytes()
}
