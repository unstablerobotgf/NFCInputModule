#!/bin/bash
# usage: run7.sh TAG MAP PRI [ONLY]
cd /home/claude/fw
MAP="$2" python3 -I swap6.py m8.kicad_pcb m7s.kicad_pcb | tail -1
ONLY=$4 PRI="$3" DST=/home/claude/fw/$1.kicad_pcb timeout 900 python3 -u -I drive7.py 2>&1 | grep -vE "rejected|routed (\+|GND|/BO|Net)"
