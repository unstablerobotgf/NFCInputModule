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

fn finish(len: usize) -> ! {
    let n = streak() + 1;
    unsafe {
        write_volatile(addr_of_mut!((*rec()).len), len as u32);
        write_volatile(addr_of_mut!((*rec()).magic), MAGIC);
        write_volatile(addr_of_mut!((*rec()).streak), STREAK_TAG | n);
    }
    cortex_m::asm::dsb();
    if n >= DFU_AFTER { crate::system::boot::reboot_to_bootloader() } else { crate::system::boot::reboot() }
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

/// True if the previous run crashed and nobody has read the record yet.
pub fn pending() -> bool {
    unsafe { read_volatile(addr_of_mut!((*rec()).magic)) == MAGIC && read_volatile(addr_of_mut!((*rec()).len)) as usize <= CAP }
}

/// Append the record to `out` and clear it.
pub fn report(out: &mut impl Write) {
    if !pending() {
        return;
    }
    let len = unsafe { read_volatile(addr_of_mut!((*rec()).len)) } as usize;
    let _ = out.write_str("previous run crashed: ");
    for i in 0..len {
        let b = unsafe { read_volatile(addr_of_mut!((*rec()).text).cast::<u8>().add(i)) };
        let _ = out.write_char(if b == b'\n' || b.is_ascii_graphic() || b == b' ' { b as char } else { '?' });
    }
    let _ = out.write_str("\r\n");
    unsafe { write_volatile(addr_of_mut!((*rec()).magic), 0) };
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
