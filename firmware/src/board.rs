//! Board revision pin maps. Pick exactly one with `--features board-rev0` or `board-rev2`.
//! rev0 = original OSHPark V1, rev2 = the JLCPCB v8 board (pin map from the KiCad netlist).

use embassy_stm32::exti::ExtiInput;
use embassy_stm32::gpio::{Input, Level, Output, Pull, Speed};
use embassy_stm32::mode::Async;
use embassy_stm32::spi::{self, Spi};
use embassy_stm32::spi::mode::Master;
use embassy_stm32::time::Hertz;
use embassy_stm32::{Peri, bind_interrupts, dma, exti, interrupt, peripherals, usb};

#[cfg(all(feature = "board-rev0", feature = "board-rev2"))]
compile_error!("enable only one of board-rev0 / board-rev2");
#[cfg(not(any(feature = "board-rev0", feature = "board-rev2")))]
compile_error!("enable one board feature: board-rev0 or board-rev2");

#[cfg(feature = "board-rev0")]
pub const NAME: &str = "rev0 (V1, OSHPark)";
/// ST25R300 RESET pin number on port B (raw access before init, see boot.rs).
#[cfg(feature = "board-rev0")]
pub const NFC_RST_PB: usize = 1;
#[cfg(feature = "board-rev2")]
pub const NFC_RST_PB: usize = 7;
#[cfg(feature = "board-rev2")]
pub const NAME: &str = "rev2 (v8, JLCPCB)";

// rev0: IRQ on PA3 (EXTI3). rev2: IRQ on PA15 (EXTI15).
#[cfg(feature = "board-rev0")]
bind_interrupts!(pub struct Irqs {
    OTG_FS => usb::InterruptHandler<peripherals::USB_OTG_FS>;
    GPDMA1_CHANNEL0 => dma::InterruptHandler<peripherals::GPDMA1_CH0>;
    GPDMA1_CHANNEL1 => dma::InterruptHandler<peripherals::GPDMA1_CH1>;
    EXTI3 => exti::InterruptHandler<interrupt::typelevel::EXTI3>;
});
#[cfg(feature = "board-rev2")]
bind_interrupts!(pub struct Irqs {
    OTG_FS => usb::InterruptHandler<peripherals::USB_OTG_FS>;
    GPDMA1_CHANNEL0 => dma::InterruptHandler<peripherals::GPDMA1_CH0>;
    GPDMA1_CHANNEL1 => dma::InterruptHandler<peripherals::GPDMA1_CH1>;
    EXTI15 => exti::InterruptHandler<interrupt::typelevel::EXTI15>;
});

/// Everything the ST25R300 driver needs, already configured.
pub struct NfcPins {
    pub spi: Spi<'static, Async, Master>,
    pub nss: Output<'static>,
    pub rst: Output<'static>,
    pub irq: ExtiInput<'static, Async>,
}

/// Board-level pieces that are not part of the NFC link.
pub struct Board {
    pub nfc: NfcPins,
    /// ~SLEEP from the laptop (low = host asleep).
    pub sleep_n: Input<'static>,
    pub iwdg: Peri<'static, peripherals::IWDG>,
    pub usb: Peri<'static, peripherals::USB_OTG_FS>,
    pub usb_dp: Peri<'static, peripherals::PA12>,
    pub usb_dm: Peri<'static, peripherals::PA11>,
}

pub fn spi_config() -> spi::Config {
    let mut c = spi::Config::default();
    c.mode = spi::MODE_1; // DS14655 5.15.2: CPOL 0, CPHA 1, MSB first, 10 MHz max
    c.frequency = Hertz(5_000_000); // RFAL default
    c
}

pub fn split(p: embassy_stm32::Peripherals) -> Board {
    #[cfg(feature = "board-rev0")]
    let (spi, nss, rst, irq, sleep_n) = (
        Spi::new(p.SPI1, p.PA1, p.PA7, p.PA6, p.GPDMA1_CH0, p.GPDMA1_CH1, Irqs, spi_config()),
        p.PB0,
        p.PB1,
        ExtiInput::new(p.PA3, p.EXTI3, Pull::None, Irqs),
        p.PB5,
    );
    #[cfg(feature = "board-rev2")]
    let (spi, nss, rst, irq, sleep_n) = (
        Spi::new(p.SPI1, p.PB3, p.PB5, p.PB4, p.GPDMA1_CH0, p.GPDMA1_CH1, Irqs, spi_config()),
        p.PB6,
        p.PB7,
        ExtiInput::new(p.PA15, p.EXTI15, Pull::None, Irqs),
        p.PA10,
    );

    Board {
        nfc: NfcPins {
            spi,
            nss: Output::new(nss, Level::High, Speed::VeryHigh),
            // RESET is active high (DS14655 5.1): start held in reset; init() releases it.
            rst: Output::new(rst, Level::High, Speed::Low),
            irq,
        },
        sleep_n: Input::new(sleep_n, Pull::Up), // no pull on the board: floating reads awake
        iwdg: p.IWDG,
        usb: p.USB_OTG_FS,
        usb_dp: p.PA12,
        usb_dm: p.PA11,
    }
}
