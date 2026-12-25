# NFC Input Module

A contactless smart card reader for the Framework Laptop 16 input deck. An ST25R300 NFC front end sits behind an STM32U575, and the laptop sees a standard USB smart card reader: cards work with PC/SC software and the operating system's own CCID driver.

![Rev2 render, component side](hardware/renders/release_2026-12-17/hero_bottom_purple.png)

## What it does

- **Smart card reader (CCID).** ISO 14443-A cards show up in PC/SC with their ATR, and APDUs go straight to the card. Tested over PC/SC on Windows with a DESFire EV3 and a JCOP4 JavaCard; NTAG-class tags read from the console. Linux is untested.
- **Firmware updates over USB.** A standard DFU detach (`dfu-util -e`, the console's `dfu` or the web page's button) restarts the module into the STM32's ROM DFU bootloader, where STM32CubeProgrammer or dfu-util writes the new firmware. No probe or jumper needed after the first flash. fwupd can't do this yet: it needs a quirk that hasn't been written.
- **A console** on a CDC serial port, for driving the reader by hand: field control, raw frames, ISO-DEP sessions and supply measurements.
- **A diagnostics interface** (WinUSB and WebUSB) with a live RF trace, fault injection and a view of the antenna's operating point. `firmware/tools/web/index.html` is a single-file page for it, and `firmware/tools/diag.py` is the command-line twin.

## Status

| Board | State |
|:--|:--|
| rev0, the original OSHPark board | Built, with the AGD rework. Runs the current firmware: CCID, DFU, console and diagnostics all verified on Windows. |
| rev2, this repository's `hardware/` | Ordered from JLCPCB on 2026-12-17. Not yet assembled; the RF match still needs tuning on a VNA. |

The USB VID:PID is the pid.codes test pair 1209:0001 until the project has its own.

## Repository

| Path | What's there |
|:--|:--|
| `hardware/` | KiCad 10 project, fab outputs (`fab/`), DigiKey BOM (`bom/`), renders, the rev0 design (`history/`) and the scripts from the board's reconstruction (`tools/`) |
| `firmware/` | Embassy (Rust) firmware for both board revisions, plus host tools: `diag.py`, the WebUSB page, scope helpers |
| `docs/` | Hardware architecture (PDF), build guide, schematic PDF |
| `analysis/` | Coil and matching models, and antenna recordings from rev0 |

## Documents

- [Hardware architecture, REP-HW-2026-003](docs/REP-HW-2026-003_hardware_architecture.pdf): block diagram, parts, RF network, interfaces, design decisions and open risks.
- [Build guide](docs/BUILD.md): ordering, hand assembly, first flash, checks and antenna tuning.
- [Firmware](firmware/README.md): building, flashing, the console, USB interfaces and the diagnostics protocol.
- [Schematic](docs/NFCInputModule_schematic_rev2.pdf).

## Licence

Hardware under CERN-OHL-S-2.0, firmware and tools under MIT. See [LICENSE](LICENSE) for which applies where.
