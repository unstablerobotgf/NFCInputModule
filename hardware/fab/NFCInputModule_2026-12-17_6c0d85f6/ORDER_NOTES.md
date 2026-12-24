# NFCInputModule: JLCPCB fab package (2026-12-17)

Built from `NFCInputModule.kicad_pcb` md5 `6c0d85f69971903ee12f3eb59149c561` with kicad-cli 10.99.0.
Upload **`NFCInputModule_JLCPCB_gerbers.zip` only** (11 layers + PTH/NPTH drill). The `gerbers/` folder also holds drill maps, a drill report and the job file, kept out of the zip on purpose.

## Order form

| Field | Value |
|---|---|
| Layers | 4 |
| Size | 131.0 x 33.83 mm |
| Thickness | **0.8 mm** (Framework's 1.0t C1 needs a milled 0.8 mm step on the top lip to slide under the vent plate) |
| Outer copper | 1 oz |
| Finish | ENIG |
| Mask colour | your choice (stackup says Purple; 3D preset is red) |
| Assembly | none (hand assembled) |

**Also buy 2x Keystone 24929** (steel M2.5 SMT nut, 0.31 mm tall) for H1/H2. The deck's magnets pull on these; a bare FR4 board has nothing for them to hold.

The `.gbrjob` still records 0.955 mm, 2 oz outer and purple from the Framework template stackup; the order form governs.

## Checks run on this exact board

- DRC (zones refilled, schematic parity): 0 errors besides 4 waived courtyard overlaps; 0 unconnected; parity 0.
- ERC: 0 errors.
- JLC capability rules (scratch copy): no copper-to-edge, PTH hole-to-track or via issues.
- Every Gerber and drill file parses with `kicad-cli gerber info --strict`.
- Rasterised overlay: no copper, silk, paste, plane or drill outside the outline; no silk on mask openings.
- Drills: 96 x 0.254 PTH (vias and AE1), 4 x 1.0 PTH (J2), 2 x 3.7 PTH (H1/H2), 2 x 2.1 NPTH (H3/H4).

Hashes for every file are in `MANIFEST.sha256.txt`. Renders are in `renders/release_2026-12-17/`.
