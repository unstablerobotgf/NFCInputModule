# Building an NFC Input Module

From a bare board to a reader that Windows lists as a smart card reader. The hardware itself is described in [REP-HW-2026-003](REP-HW-2026-003_hardware_architecture.pdf); the firmware in [firmware/README.md](../firmware/README.md).

Each step ends with what you should see. Steps marked *(assumed)* have not been run on rev2 yet.

## 1. Order the board

Upload `hardware/fab/NFCInputModule_2026-12-17_6c0d85f6/NFCInputModule_JLCPCB_gerbers.zip` only. The folder's `ORDER_NOTES.md` lists every check that was run on it.

| Field | Value |
|:--|:--|
| Layers | 4 |
| Size | 131.0 x 33.83 mm |
| Thickness | **0.8 mm** |
| Outer copper | 1 oz |
| Finish | ENIG |
| Assembly | none |

The order form governs. The board file's stackup matches it, but its prepreg and core split is a placeholder.

## 2. Get the parts

- `hardware/bom/NFCInputModule_DigiKey_BOM_2026-12-19.csv` has every part, with notes. Its quantities cover three boards plus tuning spares.
- `hardware/bom/digikey_upload_MPN_qty.csv` is the same list as MPN + quantity, for DigiKey's BOM upload.
- Two **Keystone 24929** steel nuts per board go on H1/H2. The deck's magnets pull on them; without them the module doesn't hold.
- One Fair-Rite 38M4020AA1212 ferrite sheet (120 x 120 mm) covers several boards. It's cut to the coil outline and goes on the back of the coil.

## 3. Assemble

Everything is on the bottom side. A suggested order, smallest clearance first:

1. **U1 (ST25R300) and U2 (STM32U575).** Both are QFNs with an exposed pad. Tin the pads, flux, then hot air, or paste and hot air.
2. **Check U1 pin 23 (AGD) for a short to ground** before going further. Near 0 Ω means solder from the exposed pad has bridged it, and every ST25R300 self-measurement will read nonsense. On rev0 this short was in the design and needed a trace cut.
3. **Y1** and its load caps C31/C32.
4. **Decoupling and the rest of the passives.**
5. **The RF network last:** L1/L2, C3 to C12, R2/R3. Leave C37/C38 empty for tuning.
6. **H1/H2 nuts.** J2 (SWD header) only if you want a probe; it's DNP by default.

You should see: no bridges on either QFN under a loupe, and no short between +5V, +3V3 and GND.

## 4. First power and first flash

There's no regulator: the board runs from the laptop's +5V and +3V3 on the J1 pogo pads (pin 2 +5V, pin 8 +3V3, pins 1 and 7 GND). A bench supply on those pads with a current limit works too *(assumed)*.

A blank STM32 needs the ROM bootloader once:

1. Bridge **JP2 (BOOT0)** and power up. The PC should show "STM32 BOOTLOADER" (DFU, 0483:DF11).
2. Build and flash (from `firmware/`):
   ```
   cargo rev2
   python tools/elf2bin.py target/thumbv8m.main-none-eabihf/release/nfc-input-module fw.bin
   STM32_Programmer_CLI -c port=usb1 -d fw.bin 0x08000000 -v -s 0x08000000
   ```
3. Remove the JP2 bridge. Later updates need no jumper: `dfu-util -e`, the console's `dfu` command or the web page's updater button all reach the bootloader (fwupd will once its quirk exists).

You should see: a COM port named "NFC Input Module", plus "Sierpinski Systems NFC Input Module CCID 0" in PC/SC.

## 5. Check it

Open the COM port (any baud rate) and run:

| Command | Expect |
|:--|:--|
| `status` | `IC_ID 0xb1`, `osc_ok true`, `agd_ok true` |
| `poll off`, then `rf` | AGD about 1.50 V, VDD_A about 2.98 V, VDD_D about 1.17 V, VDD_IO about 3.3 V, VDD about 5.1 V |
| `field on`, `uid`, `field off` with a card on the coil | the card's UID, ATQA and SAK |
| `poll on` | auto-poll back on, so CCID sees cards again |

`agd_ok false`, or AGD reading 0 V, means pin 23 is shorted (step 3.2). `osc_ok false` points at Y1 or its caps.

## 6. Tune the antenna *(assumed)*

Every RF value is a model result, so the first board should go on a VNA:

- Fit the ferrite sheet and put the module in the chassis first: the magnesium deck plate detunes the coil.
- The target is about 30 - j6 Ω at 13.56 MHz, seen from the RFO pins (ST AN6092 describes the method).
- C7/C8 start at 82 pF on purpose. Add capacitance with C37/C38; the BOM includes a trim kit (2.2, 4.7, 6.8, 15 and 22 pF) and spares (100 pF for C7/C8, 39 and 47 pF for C5/C6).
- Keep both sides equal: the network is differential, and C37 mirrors C38.

The web page's Antenna view (`firmware/tools/web/index.html`) shows the live I/Q operating point and driver current. It's a quick way to compare boards, or to see the coil change as you add trim capacitance.

## 7. Fit it

Slide the board under the vent plate and let the magnets pull it onto the pogo pins. Windows binds its own CCID driver; no install needed. Linux is untested.
