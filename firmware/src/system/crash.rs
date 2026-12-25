//! Crash recorder: a panic or HardFault writes its text to fixed RAM and restarts the app; the third
//! crash in a row (no stable minute between) goes to ROM DFU instead. The ROM only uses
//! 0x2000_0000..0x2000_3FFF, so the record survives for a DFU read or the console.

use core::fmt::Write;
use core::ptr::{addr_of_mut, read_volatile, write_volatile};

/// SRAM3: above .bss, far below the stack top (0x200C_0000). Nothing else uses it.
pub const ADDR: u32 = 0x2008_0000;
const MAGIC: u32 = 0xDEAD_C0DE;
const CAP: usize = 248;
/// Upper half tags `streak` as valid (SRAM is random at power-on).
const STREAK_TAG: u32 = 0x5743_0000;
/// Consecutive crashes before parking in ROM DFU.
const DFU_AFTER: u32 = 3;

#[repr(C)]
struct Record {
    magic: u32,
    len: u32,
    text: [u8; CAP],
    streak: u32,
}

fn rec() -> *mut Record {
    ADDR as *mut Record
}

struct Recorder(usize);

impl Write for Recorder {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        for &b in s.as_bytes() {
            if self.0 < CAP {
                unsafe { write_volatile(addr_of_mut!((*rec()).text).cast::<u8>().add(self.0), b) };
                self.0 += 1;
            }
        }
        Ok(())
    }
}

/// Seal the record and bump the streak; returns the new streak.
fn seal(len: usize) -> u32 {
    let n = streak() + 1;
    unsafe {
        write_volatile(addr_of_mut!((*rec()).len), len as u32);
        write_volatile(addr_of_mut!((*rec()).magic), MAGIC);
        write_volatile(addr_of_mut!((*rec()).streak), STREAK_TAG | n);
    }
    cortex_m::asm::dsb();
    n
}

fn finish(len: usize) -> ! {
    if seal(len) >= DFU_AFTER { crate::system::boot::reboot_to_bootloader() } else { crate::system::boot::reboot() }
}

/// RCC_CSR as found at boot (reset-cause flags in bits 25..31).
static RESET_CSR: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);

/// First thing in main: save and clear the reset-cause flags.
pub fn take_reset_flags() {
    use embassy_stm32::pac::RCC;
    RESET_CSR.store(RCC.csr().read().0, core::sync::atomic::Ordering::Relaxed);
    RCC.csr().modify(|w| w.set_rmvf(true));
}

/// Why the MCU last reset, for the console.
pub fn reset_cause() -> &'static str {
    let c = embassy_stm32::pac::rcc::regs::Csr(RESET_CSR.load(core::sync::atomic::Ordering::Relaxed));
    if c.iwdgrstf() {
        "watchdog"
    } else if c.borrstf() {
        "power-on or brown-out"
    } else if c.sftrstf() {
        "software (crash, dfu, reset)"
    } else if c.pinrstf() {
        "reset pin"
    } else {
        "other"
    }
}

/// Length of the previous run's record, latched at boot for this whole run (u32::MAX = none).
static LAST_LEN: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(u32::MAX);

/// After `embassy_stm32::init` (SRAM3 clock on). A watchdog reset counts as a crash, so a watchdog loop
/// also ends in DFU. Then latches the record for this run: Windows raises DTR by itself on
/// enumeration, so a greeting sent then is lost, and the record must survive for `board` to show.
pub fn note_reset() {
    if embassy_stm32::pac::rcc::regs::Csr(RESET_CSR.load(core::sync::atomic::Ordering::Relaxed)).iwdgrstf() {
        let mut w = Recorder(0);
        let _ = w.write_str("watchdog reset: the executor stalled or the reader made no progress for 15 s");
        if seal(w.0) >= DFU_AFTER {
            crate::system::boot::reboot_to_bootloader();
        }
    }
    if pending() {
        LAST_LEN.store(unsafe { read_volatile(addr_of_mut!((*rec()).len)) }, core::sync::atomic::Ordering::Relaxed);
        unsafe { write_volatile(addr_of_mut!((*rec()).magic), 0) }; // a clean reboot reports nothing
    }
}

/// Crashes in a row since the last stable minute (0 if none).
pub fn streak() -> u32 {
    let s = unsafe { read_volatile(addr_of_mut!((*rec()).streak)) };
    if s & 0xFFFF_0000 == STREAK_TAG { s & 0xFFFF } else { 0 }
}

/// Called once the app has run a while without crashing.
pub fn clear_streak() {
    unsafe { write_volatile(addr_of_mut!((*rec()).streak), 0) };
}

/// True if a sealed record is waiting for `note_reset` to latch it.
fn pending() -> bool {
    unsafe { read_volatile(addr_of_mut!((*rec()).magic)) == MAGIC && read_volatile(addr_of_mut!((*rec()).len)) as usize <= CAP }
}

/// Append the previous run's crash text to `out`, if it crashed. Kept for the whole run.
pub fn report(out: &mut impl Write) {
    let len = LAST_LEN.load(core::sync::atomic::Ordering::Relaxed) as usize;
    if len > CAP {
        return;
    }
    let _ = out.write_str("previous run crashed: ");
    for i in 0..len {
        let b = unsafe { read_volatile(addr_of_mut!((*rec()).text).cast::<u8>().add(i)) };
        let _ = out.write_char(if b == b'\n' || b.is_ascii_graphic() || b == b' ' { b as char } else { '?' });
    }
    let _ = out.write_str("\r\n");
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    cortex_m::interrupt::disable();
    let mut w = Recorder(0);
    let _ = write!(w, "panic: {info}");
    finish(w.0)
}

#[cortex_m_rt::exception]
unsafe fn HardFault(ef: &cortex_m_rt::ExceptionFrame) -> ! {
    let r = |a: u32| unsafe { read_volatile(a as *const u32) };
    let mut w = Recorder(0);
    let _ = write!(
        w,
        "hardfault: pc {:#010x} lr {:#010x} cfsr {:#010x} hfsr {:#010x} bfar {:#010x} mmfar {:#010x}",
        ef.pc(),
        ef.lr(),
        r(0xE000_ED28),
        r(0xE000_ED2C),
        r(0xE000_ED38),
        r(0xE000_ED34)
    );
    finish(w.0)
}
