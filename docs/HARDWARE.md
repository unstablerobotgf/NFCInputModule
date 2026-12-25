# Hardware overview

The NFC Input Module is a contactless smart card reader for the Framework Laptop 16 input deck. It is a 131.0 x 33.83 mm, 4-layer, 0.8 mm board. An STM32U575 talks USB to the laptop and drives an ST25R300 NFC front end. The laptop supplies +5V and +3V3 directly, so there is no regulator on the board.

![Rev2, component side](../hardware/renders/release_2026-12-17/hero_bottom_purple.png)

This page describes **rev2**, the board in [`hardware/`](../hardware), ordered from JLCPCB on 2026-12-17. Rev0 is the original OSHPark board and is mentioned where it differs. See also the [schematic](NFCInputModule_schematic_rev2.pdf), the [build guide](BUILD.md) and the [firmware README](../firmware/README.md).

> Rev2 has not been assembled yet. Its RF figures are calculated or modelled. Measurements on this page come from rev0 and say so.

## How it fits together

![Block diagram](images/block_diagram.svg)

- **Power:** +5V feeds the ST25R300, with its transmitter supply (VDD_TX) going through ferrite bead FB1. +3V3 feeds the MCU and the ST25R300's I/O. Each rail has 10 µF of bulk capacitance.
- **Data:** the MCU is the only path between USB and the reader chip, over SPI plus an interrupt and a reset line.
- **RF:** the ST25R300 drives the coil differentially through an EMC filter, a capacitive match and damping resistors.

## Main parts

| Ref | Part | What it does |
|:--|:--|:--|
| U2 | STM32U575CIU6 | USB device and reader firmware. Runs from its internal oscillator, so it has no crystal. |
| U1 | ST25R300-AQET | NFC front end |
| Y1 | NDK CS01188-27.12M | Clock for U1, with 12 pF load capacitors |
| AE1 | PCB coil, 3 turns, 30 x 76 mm | Antenna, about 2 µH in the model |
| Ferrite sheet | Fair-Rite 38M4020AA1212, cut to size | Sits between the coil and the magnesium chassis |
| FB1 | Murata BLM15PX121SZ1D, 120 Ω at 100 MHz | Filters +5V for the transmitter supply |
| D1 to D5 | TDK, Panasonic and Bourns varistors | ESD protection on +3V3, +5V, D+, D- and ~SLEEP |
| R1 | 180 kΩ to ground | Tells the deck this is a small input module |
| H1, H2 | Keystone 24929 steel nuts | Give the deck's magnets something to hold |
| J2, JP1, JP2 | SWD header (not fitted) and solder jumpers | Debugging, reset and forcing the bootloader |

The full parts list is in [`hardware/bom/`](../hardware/bom).

## RF network

![RF network from the schematic](images/rf_network.png)

The two halves mirror each other. Following the lower one from the chip to the coil:

| Parts | Value | Purpose |
|:--|:--|:--|
| L1, C3 | 270 nH, 220 pF | EMC low-pass filter, 20.7 MHz corner |
| C5 | 43 pF, 100 V | Series match |
| C7, C38 | 82 pF, plus an empty trim position | Parallel match, tuned on the bench |
| R2 | 2.7 Ω, 0603 pulse type | Damping, sets the loaded Q |
| C9, C10 | 10 pF, 220 pF | Divides the coil voltage to about 2.4 Vpp for the receiver |

The match aims for 30 - j6 Ω with a loaded Q of 20. C7 and C8 are fitted low on purpose: the model asks for 100 pF, and trim capacitors can only add. The [build guide](BUILD.md) covers tuning.

## Connections

### J1, pogo pads to the laptop

| Pin | Net | Notes |
|:--|:--|:--|
| 1, 7 | GND | |
| 2 | +5V | |
| 3, 5 | USB D-, D+ | PA11, PA12 |
| 4 | BOARD_ID | 180 kΩ to ground |
| 6 | ~SLEEP | Low while the laptop sleeps |
| 8 | +3V3 | |

### MCU to ST25R300

| Signal | Rev0 | Rev2 |
|:--|:--|:--|
| SPI1 SCK, MISO, MOSI | PA1, PA6, PA7 | PB3, PB4, PB5 |
| NSS | PB0 | PB6 |
| RESET | PB1 | PB7 |
| IRQ | PA3 | PA15 |
| ~SLEEP | PB5 | PA10 |

SPI runs in mode 1 at 5 MHz; the chip allows 10 MHz. On rev2, PB3, PB4 and PA15 start up as JTAG pins and the firmware remaps them. SWD on PA13 and PA14 still works, but SWO is not available.

The USB interfaces are described in the [firmware README](../firmware/README.md).

## Why it's built this way

- **No regulator.** The deck already supplies both rails.
- **0.8 mm board.** A 1.0 mm board would need a milled step to slide under the vent plate.
- **Ferrite under the coil.** The chassis would otherwise cancel most of the field. In the model, the sheet raises the field at 10 mm from 3.5 to 15.9 A/m, and moves the 1.5 A/m point from 22 to 47 mm.
- **A 30 Ω match.** At 17 Ω, each damping resistor would dissipate about 0.28 W. At 30 Ω it is about 0.18 W, which suits an 0603 pulse resistor.
- **Capacitive tuning.** ST requires it for this chip ([AN6092](https://www.st.com/resource/en/application_note/an6092-antenna-design-for-st25r210-st25r300-st25r500-and-st25r501-devices-stmicroelectronics.pdf)). Automatic antenna tuning is not used.
- **A 20.7 MHz EMC filter.** This is just above the 15 to 20 MHz that ST suggests, and well above rev0's original 11.7 MHz.
- **AGD on its own net.** Rev0 shorted this pin to ground, which broke the chip's self-measurements until it was reworked. The datasheet gives no values for its capacitors, so 1 µF and 10 nF are our choice.
- **Hand assembly.** Only two or three boards are planned.

## Measured on rev0

Supply voltages read by the ST25R300 itself, after the AGD rework (2026-12-24):

| Rail | Field off | Field on | Expected |
|:--|--:|--:|:--|
| AGD | 1.510 V | 1.504 V | 1.44 to 1.56 V |
| VDD_A | 2.979 V | 2.985 V | 3.0 V |
| VDD_D | 1.168 V | 1.168 V | 1.15 V |
| VDD | 5.112 V | 5.066 V | Laptop +5V |
| VDD_IO | 3.264 V | 3.276 V | Laptop +3V3 |
| VDD_TX | 4.960 V | 4.914 V | VDD after FB1 |
| VDD_DR | 4.949 V | 4.574 V | Regulated below VDD_TX |

How far the antenna's I/Q reading moves from its empty position, over a 238 s recording:

| Near the coil | Median (steps) | Peak (steps) |
|:--|--:|--:|
| Nothing | 0.1 | 1.0 |
| A hand | 0.9 to 1.3 | 31.2 |
| A JavaCard, sliding across | 45.4 | 103.2 |
| A JavaCard with a hand on it | 41.0 | 43.8 |
| Nothing, at the end | 7.7 | 7.7 |

The chip also reports driver current, but ST says that reading is only accurate above 100 mA ([AN6514](https://www.st.com/resource/en/application_note/an6514-how-to-use-dynamic-power-output-in-rfal-on-st25r500-family-devices-stmicroelectronics.pdf)), so it is left out here. The recordings are in [`analysis/antenna_recordings/`](../analysis/antenna_recordings).

## Known issues and open questions

- **The rev2 match is untested.** Tune it with a VNA, with the ferrite fitted and the board in the chassis.
- **L1 and L2 losses are unknown.** They are ferrite-core parts and their Q at 13.56 MHz isn't specified. A low Q would cost range and add heat.
- **The empty reading drifts as the board warms up.** It moved 7.7 steps in the recording above. The cause isn't confirmed; the damping resistors and matching capacitors heating up are the likely suspects. The firmware's wake-up mode follows slow drift.
- **Rev2 has no test points.** Use the console's `rf` command, or probe component pads.
- **The inner layer spacing in the board file is a placeholder.** JLCPCB's exact split wasn't found. Nothing on the board needs controlled impedance.
- **The USB ID is a shared test ID** (1209:0001). It needs its own before boards are handed out more widely.
