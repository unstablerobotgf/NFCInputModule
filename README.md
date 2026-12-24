# NFCInputModule: handoff package (2026-12-15)

Framework Laptop 16 half-size input module, ST25R300 NFC reader + STM32U575CIU.
Open `NFCInputModule.kicad_pcb` in KiCad 9. The schematic file is KiCad 7 format; KiCad 9 upgrades it on open.

## Current state

`NFCInputModule.kicad_pro` is adapted from Framework's MinimalSmallInputModule project (net classes Default 0.1524 mm track and Power 0.3048 mm, vias 0.508/0.254 mm), with one change: clearance is set to 0.127 mm, because my routing used 0.127 mm. At Framework's original 0.1524 mm the board has 46 spots between 0.127 and 0.1524 mm (the original V1 board has 8). If your fab needs 0.1524 mm, those need opening up. The original V1 project settings were lost with the schematic, so these rules are a reconstruction.

| File | What it is |
|---|---|
| `NFCInputModule.kicad_pcb` | Board "v8": NFC + MCU moved into the 1.2 mm height band, 3-turn 30 x 76 mm coil, SPI remapped, RF network footprints resized, AGD fixed |
| `NFCInputModule.kicad_sch` / `_schematic_rev2.pdf` | Rev 2 draft schematic with the ST-style RF network and the new MCU pin map |

The schematic and board are NOT linked by symbol paths for the parts added in rev 2. Use "Update PCB from Schematic" with care (re-link by reference).

## Verified (my own geometry scripts in tools/, not KiCad DRC)

- No split nets; no dangling track ends; every track segment is 0/45/90 degrees.
- No clearance under 0.127 mm except C20 pad 2 to a +5V track (0.098 mm), which is in the original V1 board.
- Height zones (Framework C1 drawing): all bottom-side parts sit inside the 1.2 mm band (y 88.4 to 106.4 mm from the notch edge).
  - R2/R3 (0603): pad copper starts at y 88.42 and the body at 88.85, so they are inside the band, but their courtyard crosses the band edge and `zones.py` flags them. Margin is 0.02 mm on the pads: review this.
- AGD (U1 pin 23) is now its own net, /AGD, with C33 (1 uF) and C34 (10 nF) to ground; no ground copper touches pin 23.
- Rev 2 netlist exported with kicad-cli (KiCad 7): SPI, IRQ, RST, SLEEP nets land on the pins listed below; R9, C37, C38 are connected.

## MCU pin map (changed from V1)

| Signal | Pin |
|---|---|
| SPI1_SCK | PB3 (39) |
| SPI1_MISO | PB4 (40) |
| SPI1_MOSI | PB5 (41) |
| NSS (software) | PB6 (42) |
| NFC_RST | PB7 (43) |
| NFC_IRQ | PA15 (38) |
| ~SLEEP | PA10 (31) |

PB3, PB4 and PA15 are JTAG pins at reset (firmware must remap); PB3 is SWO, so SWO is lost. SWD on PA13/PA14 is unchanged.

## RF network (model values, a starting BOM)

3-turn coil + 0.2 mm ferrite sheet, target 30 - j6 ohm, loaded Q 20:

| Ref | Value | Note |
|---|---|---|
| L1, L2 | 270 nH | check rating above about 250 mA peak |
| C3, C4 | 220 pF | EMC corner 20.7 MHz (V1: 680 pF, 11.7 MHz) |
| C5, C6 | 43 pF | series, C0G 100 V 1% |
| C7, C8 | 100 pF | parallel, C0G 100 V 1% |
| C37, C38 | 5.6 pF | trim beside C7/C8, DNP (on board) |
| R2, R3 | 2.8 ohm | 0603, use a 0.25 W anti-surge type; about 0.18 W each in the model |
| R9 | RQ | parallel damping across the coil, DNP, schematic only (NOT on the board) |
| C9, C12 | 10 pF | C0G 100 V |
| C10, C11 | 220 pF | about 2.4 Vpp at RFI |

Model result: about 115 mA supply current, 0.53 W, 360 mA peak coil current, 15.9 A/m at 10 mm, 55 V peak across the coil.
The target was raised from 17 to 30 ohm because 0805/1210 damping resistors do not fit between the band edge and the capacitor row; 0603 parts cannot take the 0.28 W each of the 17 ohm match.

ST requirements used (AN6092 and DS14655): capacitive match (-j4 to -j8 ohm), EMC corner 15 to 20 MHz, RFI at most 3 Vpp (aim 2.5 to 2.7), Q at most 41 for Type A 106 kbit/s, 500 mA regulator limit.

## Assumed, not measured

- Magnesium chassis 6.6 MS/m, 1.36 mm behind the coil; ferrite mu' 150, mu'' 5, 0.2 mm, 0.05 mm adhesive.
- Infinite sheets (no edge effects); inner planes 1.8 mm from the coil not modelled.
- Copper resistance scaled from the V1 coil model with a x1.4 proximity factor.
- Field renders: the `_3turn` files are the final coil at 0.53 W (15.9 A/m at 10 mm with the sheet, 3.5 A/m without; the 1.5 A/m surface reaches 47 mm vs 22 mm). The 4- and 5-turn files are earlier studies at 0.94 W.
- Nothing has been checked against hardware. Tune the match with a VNA, antenna in the chassis.

## To finish

1. Refill zones (B) and run KiCad DRC and ERC. Neither has been run (no KiCad 9 in my environment).
2. Rev 2 parts on the schematic but not on the board: R5 to R8 (GPIO and TAD links to the MCU), C35/C36 (card-emulation caps), R9 (parallel damping), TP5 to TP10. All are debug or optional parts; U1's GPIO and TAD pins sit under the densest part of the block, so I left them for hand layout.
3. C33/C34 values (1 uF, 10 nF) are assumed; the datasheet shows the capacitors but gives no values in its text.
4. ~SLEEP has 6 vias. By my count that is close to the minimum for this placement (it has to cross USB, the power tracks and D+), but its small jogs near D5 could be tidied by hand.
5. USB D+/D- still carry V1's meander and are 42.5 / 43.1 mm; reroute as a pair if you want it tidy.
6. Inner planes were pulled back from y 75.5 to 87.6 mm to clear the taller coil. Check nothing relied on them there.
7. Decide on the ferrite sheet (must fit the 0.4 mm bottom height zone) and re-run the match for the real part.
8. R2/R3 pad edge is 0.02 mm inside the height band; C20 clearance spot (0.098 mm) is from V1.
9. New board parts (C33, C34, C37, C38) and the resized R2/R3 are not linked to schematic symbols by path; re-link by reference when you update the PCB from the schematic.

## Folders

- `history/`: V1 original, intermediate boards (v3 to v7), the abandoned rotated layout, V1 reconstructed schematic.
- `renders/`: PCB, schematic and field images.
- `analysis/coil_and_match/`: `coil.c` (Neumann inductance), `stack.c` (layered-stack solver: metal, ferrite, eddy loss, field), `st.py` (ST-style match), plotting scripts. Build with `gcc -O3 -o stack stack.c -lm`.
- `tools/`: the layout and schematic-generator scripts as used. They have hard-coded /home/claude paths and are a record, not a polished tool.

Datasheets are not included.
