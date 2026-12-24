//! Reboot into the STM32 ROM bootloader (USB DFU on PA11/PA12), no ST-LINK needed.
//! Request = magic word in .uninit RAM + system reset; the check runs first thing in main,
//! while every peripheral is still at its reset state, so the ROM sees a clean chip.

use core::mem::MaybeUninit;
use core::ptr::{addr_of_mut, read_volatile, write_volatile};

/// STM32U575 system memory base (RM0456 Rev 7 Table 25, AN2606 Rev 71 Table 230).
const SYSTEM_MEMORY: u32 = 0x0BF9_0000;
const MAGIC: u32 = 0xB007_DF00;

#[unsafe(link_section = ".uninit.BOOT_REQUEST")]
static mut BOOT_REQUEST: MaybeUninit<u32> = MaybeUninit::uninit();

/// Mark the request and reset. The jump happens in `check_and_jump` on the next boot.
pub fn reboot_to_bootloader() -> ! {
    unsafe { write_volatile(addr_of_mut!(BOOT_REQUEST).cast::<u32>(), MAGIC) };
    cortex_m::asm::dsb();
    cortex_m::peripheral::SCB::sys_reset();
}

/// Plain reset back into this firmware.
pub fn reboot() -> ! {
    unsafe { write_volatile(addr_of_mut!(BOOT_REQUEST).cast::<u32>(), 0) };
    cortex_m::peripheral::SCB::sys_reset();
}

/// Call before `embassy_stm32::init`. Jumps to the ROM if a request is pending.
pub fn check_and_jump() {
    let p = addr_of_mut!(BOOT_REQUEST).cast::<u32>();
    if unsafe { read_volatile(p) } != MAGIC {
        return;
    }
    unsafe {
        write_volatile(p, 0); // one shot: a reset from DFU comes back to the app
        cortex_m::interrupt::disable();
        park_nfc_in_reset();
        // Reset state already: clocks on MSIS 4 MHz, no IRQs enabled, SysTick off.
        let scb = &*cortex_m::peripheral::SCB::PTR;
        scb.vtor.write(SYSTEM_MEMORY);
        cortex_m::interrupt::enable(); // ROM expects PRIMASK clear
        cortex_m::asm::bootload(SYSTEM_MEMORY as *const u32);
    }
}

/// Hold the ST25R300 in reset (RESET active high, port B on both revs) so its IRQ can't look like
/// USART activity to the ROM's interface probe (rev0 IRQ is on PA3 = USART2_RX).
unsafe fn park_nfc_in_reset() {
    use embassy_stm32::pac;
    let n = crate::board::NFC_RST_PB;
    pac::RCC.ahb2enr1().modify(|w| w.set_gpioben(true));
    pac::GPIOB.bsrr().write(|w| w.set_bs(n, true));
    pac::GPIOB.moder().modify(|w| w.set_moder(n, pac::gpio::vals::Moder::OUTPUT));
}
