"""Flat flash image from the ELF's PT_LOAD segments, by load address, 0xFF fill.
STM32CubeProgrammer mishandles the ELF's RAM-only .bss segment over DFU, so flash this instead.
Usage: python tools/elf2bin.py <elf> <bin>
"""
import struct
import sys

BASE, SIZE = 0x0800_0000, 0x20_0000

d = open(sys.argv[1], "rb").read()
phoff, = struct.unpack_from("<I", d, 0x1C)
phsz, phn = struct.unpack_from("<HH", d, 0x2A)
segs = []
for i in range(phn):
    typ, off, _va, pa, fsz, _msz, _fl, _al = struct.unpack_from("<8I", d, phoff + i * phsz)
    if typ == 1 and fsz and BASE <= pa < BASE + SIZE:
        segs.append((pa, d[off:off + fsz]))
img = bytearray(b"\xff" * (max(pa + len(b) for pa, b in segs) - BASE))
for pa, b in segs:
    img[pa - BASE:pa - BASE + len(b)] = b
open(sys.argv[2], "wb").write(img)
sp, reset = struct.unpack_from("<II", img, 0)
print(f"{len(img)} bytes, SP {sp:#010x}, reset {reset:#010x}")
