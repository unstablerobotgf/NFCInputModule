# Card recording, 2026-12-24

Rev0, calibrated I/Q antenna monitor every 20 ms with the field held on. Twelve cards, three prompted steps each: flat and still in the middle of the coil, slid around, lifted away. Recorded in two sittings (cards 1 to 8, then 9 to 12); part 2's empty steps are `empty_b` and `empty_end_b`. UIDs are replaced by stand-ins; raw radio frames and CCID messages are left out.

Empty point: I 124, Q -31, driver current 54.4 mA. Distances are in calibration steps from it.

| Card | SAK | Flat: distance | dI | dQ | Driver current |
|--:|:--|--:|--:|--:|--:|
| 1 | 00 | 112 | -106 | -36 | 80 mA |
| 2 | 20 | 94 | -89 | +29 | 35 mA |
| 3 | 08 | 75 | -16 | -73 | 112 mA |
| 4 | 00 | 131 | -126 | -37 | 80 mA |
| 5 | 20 | 111 | -55 | -96 | 128 mA |
| 6 | 20 | 70 | -32 | -62 | 106 mA |
| 7 | 20 | 93 | -91 | +19 | 42 mA |
| 8 | 20 | 61 | -61 | -7 | 64 mA |
| 9 | 20 | 77 | -76 | +14 | 48 mA |
| 10 | 20 | 128 | -125 | +29 | 32 mA |
| 11 | 20 | 14 | -12 | -7 | 61 mA |
| 12 | 20 | 107 | -105 | +22 | 38 mA |

For comparison, a palm flat on the coil (`../2026-12-24_hand_recheck`) sits at 42 to 62 steps, dI -31 to -50, dQ +29 to +36, 32 to 35 mA: inside the spread of cards 2, 7, 9, 10 and 12. Neither direction nor driver current separates a palm from a card, so wake-up has to confirm with a poll.

`python plot.py samples.csv overview.png ../2026-12-24_hand_recheck/samples.csv` redraws the figure.
