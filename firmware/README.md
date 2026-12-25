# NFC Input Module firmware

Embassy (Rust, async) firmware for the STM32U575CIU6 + ST25R300 module. It's a USB composite device: a CDC console for bring-up, a CCID smartcard reader, a DFU runtime interface that jumps to the ROM USB DFU bootloader, and a vendor diagnostics interface.

## Build

Pick the board revision with a feature. The two revisions differ only in the MCU pins.

```
cargo rev0     # original OSHPark V1: SPI1 PA1/PA6/PA7, NSS PB0, RST PB1, IRQ PA3, ~SLEEP PB5
cargo rev2     # JLCPCB v8:          SPI1 PB3/PB4/PB5, NSS PB6, RST PB7, IRQ PA15, ~SLEEP PA10
```

These are aliases for `cargo build --release --features board-revN`. Building with no board feature, or with both, is a compile error. Pin maps live in `src/board.rs`.

## Source layout

One crate, one level of folders. Each folder's `mod.rs` opens with what it owns.

| Path | Owns |
|:--|:--|
| `main.rs`, `board.rs` | clocks, task spawning, the stable-minute timer; pin maps per board revision |
| `system/` | `boot` (ROM DFU entry, reboot), `crash` (panic/HardFault record, restart and DFU policy) |
| `st25r300/` | the chip driver: `mod` (SPI, IRQs, commands), `regs`, `init` (bring-up and RFAL tables), `rf` (field, NFC-A, transceive, anticollision), `measure` (diag ADC, I/Q, regulators) |
| `reader/` | owns the chip (`NFC` mutex, `nfc_task`) and the card poll loop; `isodep` (ISO 14443-4), `pcsc` (ATR, APDUs, CLA FF pseudo-APDUs) |
| `usb/` | the composite device and descriptors; `ccid` + `ccid_class` (smartcard reader), `dfu_rt` (DFU runtime detach) |
| `console/` | the CDC line editor and board commands; `commands` (everything that drives the chip by hand) |
| `diag/` | interface 4 commands and pipe; `trace` (event types, categories), `fault` (injection), `antenna` (I/Q and supply monitor) |

Everything reaches the chip through the `reader::NFC` mutex. The driver itself only calls out to `board` and the `diag` trace and fault hooks.

Crate versions are pinned on purpose, as a set that resolves together: embassy-stm32 0.6.0, embassy-usb 0.6.0 and embassy-sync 0.8.0.
- embassy-usb 0.7 / embassy-sync 0.9 depend on a newer USB driver than embassy-stm32 0.6 does, so mixing them won't build.
- Don't copy examples from embassy `main`. Its APIs have moved past this release set.

## Flash

| How | Command |
|:--|:--|
| With a probe (SWD on TP1/TP2 on rev0, J2 on rev2) | `cargo run --release --features board-rev2`, which runs `probe-rs run --chip STM32U575CIUx` |
| Without a probe | Use the ROM USB DFU bootloader (next section) |

## ROM bootloader (USB DFU, no ST-LINK)

**Four ways in:**
- Send a standard DFU_DETACH to interface 3, for example `dfu-util -e`. fwupd needs a quirk first (see Next). See "USB interfaces" below.
- Type `dfu` in the console.
- Do a "1200 baud touch": open the port at 1200 baud, then drop DTR. For example, on Linux run `stty -F /dev/ttyACM0 1200`. On Windows, open and close the port at 1200 baud from pyserial.
- Bridge JP2 (BOOT0) at power-up. This is the hardware fallback.

**What happens:**
1. The firmware writes a magic word to `.uninit` RAM and resets.
2. On the next boot, `boot::check_and_jump()` runs before any clocks or peripherals are touched.
3. It holds the ST25R300 in reset, so its IRQ line can't look like UART traffic to the ROM's interface probe.
4. It jumps to the system memory at `0x0BF9_0000` (RM0456 Table 25, AN2606 Table 230).

The ROM enumerates as "STM32 BOOTLOADER" (DFU, VID 0483 / PID DF11).

**Flashing over DFU:**

Flash a flat `.bin`, not the ELF. Over DFU, CubeProgrammer trips on the ELF's RAM-only `.bss` segment ("failed to download Sector[0]").

```
cargo rev0
python tools/elf2bin.py target/thumbv8m.main-none-eabihf/release/nfc-input-module fw.bin
STM32_Programmer_CLI -c port=usb1 -d fw.bin 0x08000000 -v -s 0x08000000
```

| Tool | Command | Windows driver |
|:--|:--|:--|
| STM32CubeProgrammer | as above | Installs its own (WinUSB) |
| dfu-util | `dfu-util -a 0 -s 0x08000000:leave -D fw.bin` | Bind WinUSB with Zadig first |

`-s` starts the app with a jump, not a reset, so VTOR still points at the ROM. cortex-m-rt's `set-vtor` and `set-sp` features fix that; without them the app hangs at its first interrupt and never enumerates.

**Verified on rev0 hardware (2026-12-23):**
- Option bytes: RDP level 0, TZEN = 0, nSWBOOT0 = 1 (BOOT0 from the pin).
- The `dfu` command reaches the ROM DFU device in under a second; `-s` brings the app back.
- Starting from DFU and a clean power-on both enumerate as COM ports.

## Console

The CDC ACM port is 115200 or anything else; the baud rate is ignored except for the 1200 touch. Type `help` for the list:

**Auto-poll owns the RF at boot** (it feeds CCID), so the RF commands refuse to run until you type `poll off`. `status`, `rd` and `dump` always work.

| Command | Does |
|:--|:--|
| `poll on` / `poll off` | Card auto-poll for CCID. Off drops the card and hands the RF to the commands below |
| `wu [on\|off]`, `wu diff <n> [q]`, `wu period <code>`, `wu avg <code>` | Wake-up between polls (works with auto-poll on); no arguments = settings, counters and live readings |
| `ce [on\|off]`, `ce uid <hex>`, `ce text <words>`, `ce url <link>` | Card emulation: answer another reader as an NDEF tag (auto-poll steps aside). UID 4 or 7 bytes; text up to 119 bytes, links up to 121 after their prefix. No arguments = settings, state, counters and IRQs seen |
| `init` | Resets and brings up the ST25R300. Prints IC_ID (expect 0xB0 to 0xB7), STATUS1 and the regulator setting |
| `status` | OPERATION, STATUS1 (osc_ok / agd_ok), IC_ID, whether the chip is still set up, and re-inits since boot |
| `chipreset` | Resets the ST25R300 without `init`, as a brown-out would. The poll loop should re-init it within about 2 s |
| `field on` / `field off` | Switches the RF field (with collision avoidance) and sets NFC-A 106 mode |
| `reqa`, `wupa` | Sends the 7-bit short frame and prints ATQA |
| `uid` | WUPA plus the single-card cascade. Prints UID and SAK |
| `rats` | WUPA, select, RATS. Opens an ISO-DEP session and decodes the ATS |
| `apdu <hex>` | One APDU in the open session (spaces between bytes allowed) |
| `getversion` | DESFire GetVersion, decoded |
| `deselect` | S(DESELECT), ends the session |
| `rd`, `wr`, `dump` | Raw register access. `dump` skips the clear-on-read IRQ registers |
| `board` | Board name, why the MCU last reset, the watchdog's PR/RLR, and the previous run's crash text if it crashed |
| `sleep`, `sleep test asleep\|awake\|auto` | ~SLEEP, USB suspend and the resulting host state; the test forms pretend the laptop sleeps or wakes |
| `wdtest`, `crashtest` | Hang (the watchdog resets it about 4 s later) or panic on purpose. Both count toward the crash streak |
| `dfu`, `reset` | The bootloader jump, and a plain reset |

**If `init` fails with `OscNotReady`,** it tells you which bit is low:
- `agd_ok` low on rev0 means the AGD rework (cut plus caps) isn't done.
- `osc_ok` low points at the 27.12 MHz crystal.

## CCID smartcard reader

Interface 2 is a USB CCID reader. Windows binds its inbox `usbccid` driver (no INF), and the reader shows up in PC/SC as "Sierpinski Systems NFC Input Module CCID 0" (manufacturer string + CCID interface string). The CCID class in `src/usb/ccid_class.rs` is ported from embassy-usb 0.7 because the published embassy-stm32 0.6 still implements embassy-usb-driver 0.2. Delete it and switch to `embassy_usb::class::ccid` once embassy-stm32 moves on.

- **Exchange level is short APDU** (dwFeatures 0x000204BA, max message 271 bytes), modelled on the uTrust 3720 and OMNIKEY 5022 descriptors.
- **The poller** (`src/reader/mod.rs`) runs every 250 ms. With no card, the field is on for about 7 ms per round. An ISO-DEP card is checked with R(NAK) (it answers R(ACK)); a storage card is checked with HLTA + WUPA + re-select. Two misses in a row count as removal.
- **ATR per PC/SC Part 3:** `3B 8n 80 01 <ATS historical bytes> TCK` for ISO-DEP cards, and `3B 8F 80 01 80 4F 0C A0 00 00 03 06 03 NN NN 00 00 00 00 TCK` for storage cards (NN NN from SAK: 0001 Classic 1K, 0002 4K, 0026 Mini, 0003 Ultralight/NTAG).
- **Pseudo-APDUs handled by the reader:** `FF CA 00 00` (UID), `FF CA 01 00` (ATS historical bytes), `FF B0 00 <page> <Le>` (Type 2 READ, storage cards only). No UPDATE BINARY yet.
- **IccPowerOn after commands field-cycles the card**, so a host reset really resets it.
- **Commands taking over a second** (S(WTX)) send a time-extension message every second.

**Verified on rev0 (2026-12-23)** with pyscard through Windows PC/SC on a DESFire EV3:

```
ATR: 3B 81 80 01 80 80
GET DATA UID: 04 xx xx xx xx xx xx  SW 9000
GetVersion: 04 01 01 33 00 1A 05 / 04 01 01 03 00 1A 05 / 04 xx xx xx xx xx xx (UID) xx xx xx xx xx (batch) xx xx (week, year)  SW 9100
```

## USB interfaces

| If | Class | Name | Endpoints | Host driver |
|:--|:--|:--|:--|:--|
| 0, 1 | CDC ACM | NFC Input Module | int 0x81, bulk 0x01 / 0x82 | usbser (Windows), cdc_acm (Linux) |
| 2 | CCID | NFC Input Module CCID | bulk 0x02 / 0x83, int 0x84 | inbox usbccid (Windows), pcsc-lite ccid (Linux) |
| 3 | DFU runtime (FE/01/01) | NFC Input Module Firmware Update | none, EP0 only | WinUSB via MS OS 2.0 (Windows), libusb |
| 4 | Vendor (FF/00/00) | NFC Input Module Diagnostics | bulk 0x03 / 0x85 | WinUSB via MS OS 2.0 (Windows), libusb, WebUSB |

- **All five IN endpoints are in use** (the OTG_FS core has EP1 to EP5), so a new function has to share one.
- **MS OS 2.0:** vendor code 0x01. Each WinUSB function has its own DeviceInterfaceGUID (DFU `{906E64DD-BCC0-475B-9B2B-6E073D1B5740}`, diagnostics `{E4FD66D1-881D-4545-B88A-EA0A3FB2693D}`). The set is 338 bytes, so its buffer is 512.
- **WebUSB:** platform capability with vendor code 0x02 and no landing page.
- **DFU runtime:** WillDetach, so the firmware reboots into the ROM 50 ms after DETACH and doesn't wait for a bus reset. GETSTATUS and GETSTATE answer appIDLE / appDETACH.
- **Diagnostics** speaks the framed protocol below.
- **bcdDevice** is the firmware version (0x0020 = 0.2.0), which fwupd reports.
- **Limits:** five interfaces and six handlers are raised in `.cargo/config.toml` (embassy-usb defaults to four of each). The control buffer is 128 bytes, because embassy-usb builds string descriptors in it and "NFC Input Module Firmware Update" needs 66.
- **Linux, untested:** non-root access to interfaces 3 and 4 needs a udev rule such as `SUBSYSTEM=="usb", ATTRS{idVendor}=="1209", ATTRS{idProduct}=="0001", TAG+="uaccess"`.

Verified on rev0 under Windows: every interface binds its driver with its own name in Device Manager; the 1, 13, 63 and 64 byte loopbacks match; DETACH reaches 0483:DF11 in 0.43 s.

## Diagnostics protocol (interface 4, v0)

Both directions carry `[type u8][flags u8][len u16 LE][payload]`. Events are queued in an 8 KB pipe; a full pipe drops events and reports the count (0xAE) instead of blocking the reader. Host tool: `python tools/diag.py info | ping [n] | bench [ms] | trace [mask] [secs] | record | fault ... | antenna [ms] [secs] [hold] [fine] | wake [on|off] [diff=N] [period=N] [avg=N] [every] [norecal] [secs=N|watch] | ce [on|off] [uid=HEX] [text=WORDS|url=LINK]`.

| Type | Direction | Payload |
|:--|:--|:--|
| 0x01 PING / 0x81 PONG | host / reply | echoed bytes |
| 0x02 GET_INFO / 0x82 INFO | host / reply | protocol, trace mask u32, uptime us u64, version NUL board |
| 0x03 SET_TRACE / 0x83 | host / reply | mask u32: 1 RF frames, 2 field, 4 card in/out, 8 CCID, 16 faults, 32 antenna, 64 wake-up, 128 card emulation |
| 0x04 STREAM_TEST / 0xAF, 0x84 | host / reply | ms u16; then 60-byte frames, then frames u32 + elapsed us u32 |
| 0x05 SET_FAULT / 0x85 | host / reply | drop_rx, bad_crc, flip_tx (odds per 256, 255 = always), delay us u16, injections u16 (0 off, 0xFFFF forever); empty reads back |
| 0x06 SET_MONITOR / 0x86 | host / reply | period ms u16 (0 off), flags (1 hold the field on, 2 fine I/Q), afe_gain_td (0xFF leave); reply period, flags |
| 0x07 SET_WAKEUP / 0x87 | host / reply | enabled, wut code, i_diff, q_diff, aaw code, flags (1 IRQ every measurement, 2 no auto recalibration); empty = read back; reply adds active, wakes u32, wakes with no card u32, full calibrations u32 |
| 0x08 SET_CE / 0x88 | host / reply | [enabled], or enabled, uid len, uid (7 bytes, zero padded), kind (0 text, 1 URI), UTF-8 text or whole URI; empty = read back; reply: enabled, uid len, uid 7, kind, sessions u32, APDUs u32, text or URI. A rejected value answers ERROR code 3 with the reason as text |
| 0x8F ERROR | reply | command type, code (1 unknown, 2 bad length) |
| 0xA0 PCD_TX | event | t us u32, bits u16, flags (1 parity, 2 CRC), bytes before the chip adds CRC |
| 0xA1 PICC_RX | event | t, code (0 ok, 1 timeout, 2 no response, 3 collision, 4 RX error, 5 overflow, 6 external field), detail, bytes incl. CRC |
| 0xA2 FIELD / 0xA3 CARD | event | t, on; t, present, SAK, UID |
| 0xA5 FAULT | event | t, kind (1 bit flipped: byte, bit; 2 CRC inverted; 3 TX delayed; 4 reply dropped) |
| 0xA6 ANTENNA | event | t, flags (1 field on, 2 I/Q ok, 4 rails ok, 8 fine), I i16, Q i16, regc, I_VDD_DR 0.1 mA u16, VDD_DR mV u16, VDD_TX mV u16, afe_gain_td |
| 0xA7 WAKE | event | t, kind (0 WU IRQ, 1 asleep, 2 first reference), IRQ3 WU bits (kind 1: 1 = kept calibration; kind 2: 1 = pinned), WU status, I adc i8, I ref i8, Q adc i8, Q ref i8 |
| 0xA8 CE | event | t, dir (0 frame from the reader, 1 our reply, 2 state change, 3 external field, 4 error), value (ce_state, field on/off or STATUS_STATIC3), frame bytes without CRC |
| 0xA4 CCID | event | t, dir (0 host to reader), type, slot, seq, 3 header bytes, length u16, first 64 data bytes |

Measured on rev0 (Windows, WinUSB): ping median 0.17 ms; `bench` 658 kB/s with 30,696 of 30,696 frames in order. A full RATS / GET DATA / DESELECT session traced by the reader matched the scope's decode of the air byte for byte.

**Timestamps run about 0.76% fast:** the core clock is untrimmed MSIS (no MCU crystal), measured against the scope over 5 to 27 ms intervals. RF timing is unaffected, since the ST25R300 times frames from its own crystal.

**Fault injection** (`diag.py fault crc=always count=1`, `fault off`) acts in `transceive_fwt`, on whatever is talking to the card, CCID polling included. A TX delay applies to every frame while armed; the other faults each spend one injection. Verified on rev0 with a JCOP4:
- **bad CRC:** the SELECT went out with `4c b4` instead of `b3 4b`; the scope decoded CRC BAD and the card stayed silent.
- **dropped reply:** the card's ATQA arrived (RXS, RXE), and the reader reported no response.
- **bit flip:** WUPA `52` went out as `72`, and the card ignored it.

## Web page (`tools/web/index.html`)

A single-file WebUSB page in the Sierpinski Systems house style. It shows the reader and the card as two lanes of a conversation, the computer's smart card requests between them, the card on the reader, the tricks, ping and speed test, and a button that restarts the reader into the updater.

- **Open it** in Chrome or Edge, from `http://localhost` (for example `python -m http.server` in `tools/web`). Opening it as a file should also work (assumed: Chrome treats `file:` as a secure context).
- **One program at a time:** Windows lets only one program open interface 4, so close `diag.py` while the page is connected.
- **Logs:** Save log writes the raw frame stream (`.nfcdiag`), the same format as `diag.py record`. Open log, or `?replay=file.nfcdiag` on a served page, replays one.
- **Sync:** after connecting, the page pings with a random 8-byte nonce and drops everything before the matching PONG, so a stream left mid-frame by an earlier program can't misalign it.
- **Verified:** a recorded PC/SC session replays and renders, and the card panel learns the UID, kind and ATS text from the anticollision. **Not yet verified:** connecting live over WebUSB, which needs a person to pick the device in Chrome's chooser.

**Antenna monitor** (`diag.py antenna 20 10 hold fine`, or the web page's Antenna box) samples about 47 times a second while trace mask 32 is on. Fine mode runs Calibrate WU and reads its 9-bit result, which is steady to the last step; the quick Measure I/Q is 8-bit and flickers by one. Hold keeps auto-poll from dropping the field between cards. Sample recordings and what a card and a hand look like are in `analysis/antenna_recordings/`.

**Wake-up** (`wu on` on the console, or `diag.py wake on`; off by default) lets the chip sleep between polls. It wakes up every 100 ms, pulses the field and compares I/Q with an auto-averaged reference. For the first 2 s after a poll the reference follows quickly (weight 4) while the chip cools, then the configured weight takes over without restarting (ST AN6298 5.2.4). Any movement past the window (default 7, about 8 is safe on rev0, where empty-coil noise is about 4) triggers one real poll. A palm moves I/Q as much as some cards do, so if nothing answers, the reader goes back to sleep with the current state as the reference, and it polls every 30 s regardless. The calibration is reused across restarts: calibrating while a hand moves can pin the reference at the ADC rail (about 87) and blind it. A reference within 12 of the rail polls every 2 s and recalibrates at the next restart. Keep `|ref| + diff` at 63 or less, or the chip recalibrates on every measurement (`norecal` for wide observation windows).

## Card emulation (`ce on`)

The module answers another reader as an ISO-DEP card (default UID `08 4E 46 43`, SAK 0x20) holding one NFC Forum Type 4 NDEF record: text, or a link that phones offer to open. Set them with `ce uid/text/url`, `diag.py ce uid=... text=... url=...` or the web page's Pretend card box. Settings live in RAM, so a reboot brings back the defaults; any change restarts card emulation, so a reader on the coil sees the new card at once. A 7-byte UID sets ATQA 0x44 and the chip's double-size anticollision (CE_CONFIG2 nfc_id). The ST25R300 does anticollision and RATS from CE memory (0x58) by itself; `reader/emulate.rs` handles I-blocks, R-blocks and the Type 4 APDUs. Load modulation switches the driver impedance (CE_TX_MOD1 0xF0: high-Z while modulated), with no extra parts.

- With no field, CE waits in power-down (ce_en only). On every I_eon the host must confirm with en + rx_en, then Clear FIFO and Unmask Receive Data (0x72). Leaving rx_en on all the time left the receiver deaf (field IRQs fire, receive start never does).
- A failed SELECT keeps the current selection: Windows probes other AIDs as soon as a card appears, so tests should connect with SCARD_SHARE_EXCLUSIVE.
- The 4701 checks presence with R(NAK) of the other block number; the answer is R(ACK) (ISO 14443-4 rule 12).
- Tested 5 of 5 against an Identiv uTrust 4701 F over PC/SC on rev0 (the reader-mode match; no AAT switching).
- A phone reads it too: Type 4, ATQA 0x0004, SAK 0x20, NDEF 38 of 126 bytes, and the text. Apps may call it a MIFARE Plus, because a 4-byte-UID MIFARE Plus answers with the same ATQA and SAK.

## Scope tools (`tools/scope/`)

For a Rigol DHO802 on USB (WinUSB bound with Zadig, pyvisa + pyvisa-py) and a sense coil near the antenna:
- `scope.py arm` arms a 25 Mpt single capture on the field-on edge; `scope.py fetch out.npy` reads it back (about 5 s).
- `sniff.py out.npy <dt> <x0>` decodes ISO 14443-A from the air: Modified Miller reader frames, 847 kHz Manchester card replies, parity, CRC_A and BCC.
- `send_console.py` sends console lines to the console port (`NFC_PORT`, default COM31). Run `poll off` before arming, or the polling field triggers it at once.

## Crash recorder and watchdog

A panic or HardFault writes its message (or PC, LR, CFSR, HFSR, BFAR, MMFAR) to `0x2008_0000` in SRAM3 and restarts the app. The third crash in a row (no stable minute in between) reboots into the ROM DFU bootloader instead, so a crash loop shows up as "STM32 BOOTLOADER" rather than a board that keeps dropping off USB. `crashtest` on the console panics on purpose to exercise this.

- **The independent watchdog** (IWDG, 4 s on the LSI) resets the MCU if the executor stalls. It also stops being fed if the reader makes no progress for 15 s; every chip IRQ wait counts as progress, so a slow card asking for time extensions doesn't trip it. The next boot records a watchdog reset like a crash, so a watchdog loop also ends in DFU. `wdtest` hangs on purpose.
- **Gotcha, after a DFU jump:** the ROM leaves its own IWDG prescaler write (/256, a 32 s timeout) pending, and embassy's `IndependentWatchdog::new` writes PR without waiting for `SR.PVU`, so ours was dropped. `watchdog_task` waits for the update flags and rewrites PR and RLR; `board` shows them.
- **The record is shown for the whole run that follows,** in every console greeting and in `board`, and a clean reboot clears it. Windows raises DTR by itself when the device enumerates, so a greeting sent at that moment never reaches a terminal; that's why `board` repeats it.
- The ROM only uses RAM up to `0x2000_3FFF`, so the record survives a trip through DFU with `-s` (no power cycle).
- After two crashes in a row, ST25R300 auto-init waits for a stable minute, so a fault in chip bring-up becomes a slow retry instead of a reboot loop. `init` still works by hand.

## Host sleep and chip recovery

- **The host counts as asleep** when the laptop's ~SLEEP is low or USB is suspended. The reader then drops the card, stops wake-up and card emulation, turns the field off, and powers the ST25R300 down (OPERATION = 0). It comes back on its own when the host wakes.
- **~SLEEP has no pull resistor on either board** (only J1 pin 6, a TVS and the MCU pin), so the firmware enables the internal pull-up: floating on the bench reads awake, and the laptop pulls it low.
- **The chip is checked every 2 s while no card is present:** IC_ID, plus EFD (0x57), which reads 0x23 after a chip reset and 0x89 after `init` (DS14655 Table 110). If it no longer looks set up, or the first `init` failed, the poll loop runs `init` again, backing off 1, 2, 4 ... 30 s while it keeps failing.
- **Tested on rev0 with a card on the coil:** `sleep test asleep` drops the card and parks the chip, `sleep test auto` brings both back, and `chipreset` is re-initialised in under 2 s with the card back in PC/SC. A real ~SLEEP from the laptop and a real USB suspend are not tested yet.

## USB serial number

The serial is the chip UID (`embassy_stm32::uid::uid_hex()`). An earlier build used the board name, "rev0 (V1, OSHPark)", and Windows failed the device with Code 10 (STATUS_NO_SUCH_DEVICE). Switching to the UID fixed it. The comma is the likely reason, but that's by elimination: the comma alone was never tested.

## Sources

- **ST25R300:** DS14655 Rev 2, plus ST's RFAL for ST25R300/500 (github.com/stm32duino/ST25R500). The analog config tables in `src/st25r300/init.rs` and `rf.rs` were evaluated numerically from `rfal_rfst25r500_analogConfigTbl.h`.
  - RFAL's `PROTOCOL_rx_rate_*` macros and `NRT_GPT_CONF_gptc_etx` are wrong against the datasheet, so they're not used here.
- **NRT is set more generously than RFAL's** (302 µs instead of about 165 µs). REQA/ATQA timing is fixed, so the margin costs nothing.
- **The VID:PID is the pid.codes test pair 1209:0001.** Pick a real one before handing out more than the two hand-built boards.

## Next

- Card emulation: keep the settings in flash, and record the reader's I/Q to CE memory.
- Wake-up: measure idle current, decide whether to turn it on by default, test warm-up drift (cold start vs minutes of field-on), and add it to the web page.
- Self-test at boot: every rail against its datasheet window, reported on the console and the diagnostics pipe.
- An fwupd quirk tying 1209:0001 to the ROM's 0483:DF11, tested on Linux.
- Diagnostics throughput (658 kB/s now; full-speed bulk allows about 1 MB/s) and trimming MSIS against HSI48 so timestamps are accurate.
- ISO-DEP error recovery (R(NAK) retransmission) and RX FIFO refill, which would allow FSD 256.
- Collision resolution in the NFC-A cascade.
- Test host sleep in the laptop: a real ~SLEEP, a real USB suspend, and the idle current while parked.
