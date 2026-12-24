# ISO 14443-A sniffer for a scope capture of the field (sense coil): I/Q demod, Modified Miller (PCD), Manchester/847 kHz (PICC).
import sys, numpy as np
from scipy.signal import butter, sosfilt
FC = 13.56e6; T = 128 / FC; H = T / 2; FS = FC / 16

def baseband(v, DT, fcut=2.0e6, step=128e-9):
    sos = butter(4, fcut, fs=1 / DT, output='sos'); DEC = max(1, round(step / DT)); zi = np.zeros((sos.shape[0], 2), np.complex64); parts = []
    for s in range(0, len(v), 1_000_000):
        n = np.arange(s, min(len(v), s + 1_000_000), dtype=np.float64)
        y, zi = sosfilt(sos, v[s:s + len(n)] * np.exp(-2j * np.pi * np.mod(FC * DT * n, 1.0)).astype(np.complex64), zi=zi)
        parts.append(y[::DEC].astype(np.complex64))
    return np.concatenate(parts), DT * DEC

def crc_a(b):
    c = 0x6363
    for x in b:
        x ^= c & 0xFF; x = (x ^ (x << 4)) & 0xFF; c = (c >> 8) ^ (x << 8) ^ (x << 3) ^ (x >> 4)
    return bytes([c & 0xFF, c >> 8])

def to_bytes(bits):
    if len(bits) == 7: return bytes([sum(b << i for i, b in enumerate(bits))]), True, '7-bit'
    out, par_ok = [], True
    for i in range(0, len(bits) - len(bits) % 9, 9):
        g = bits[i:i + 9]; byte = sum(b << k for k, b in enumerate(g[:8])); out.append(byte)
        par_ok &= (sum(g[:8]) + g[8]) % 2 == 1
    rest = len(bits) % 9
    return bytes(out), par_ok, (f'+{rest} bits' if rest else '')

def pcd_frames(env, dt, carrier):
    low = env < 0.5 * carrier
    edges = np.flatnonzero(np.diff(low.astype(np.int8)) == 1) + 1          # pause starts
    ends = np.flatnonzero(np.diff(low.astype(np.int8)) == -1) + 1
    starts = [e for e in edges if any((ends > e) & (ends - e < 4e-6 / dt))]   # pauses shorter than 4 us (not field off)
    frames, cur = [], []
    for e in starts:
        if cur and (e - cur[-1]) * dt > 2.6 * T: frames.append(cur); cur = []
        cur.append(e)
    if cur: frames.append(cur)
    out = []
    for f in frames:
        t0 = f[0]; pos = set()
        for e in f[1:]:
            pos.add(round((e - t0) * dt / H))                                     # in half-bits
        bits, prev, k = [], 0, 1
        while True:
            if 2 * k + 1 in pos: bits.append(1); prev = 1
            elif 2 * k in pos: bits.append(0); prev = 0
            elif prev == 1: bits.append(0); prev = 0
            else: break
            k += 1
        bits = bits[:-1]                                                          # EoC logic 0
        out.append((t0 * dt, (t0 + 2 * k * H / dt) * dt, bits))
    return out

def picc_frame(bb, dt, t_from, t_to, noise):
    i0, i1 = int(t_from / dt), int(t_to / dt)
    seg = bb[i0:i1] - np.median(bb[i0:i1]); n = np.arange(len(seg)) * dt; hb = H / dt; w = round(hb)
    e = (np.abs(np.convolve(seg * np.exp(-2j * np.pi * FS * n), np.ones(w) / w, 'same'))
         + np.abs(np.convolve(seg * np.exp(2j * np.pi * FS * n), np.ones(w) / w, 'same')))
    e[:w] = 0; e[-w:] = 0                                                       # zero-padded edges are not signal
    if e.max() < 6 * noise: return None
    thr = 0.5 * e.max(); start = np.flatnonzero(e > thr)[0]                     # 50% point of a centred window = slot start
    def slots(s0):
        out, k = [], 0
        while True:
            a, b = int(round(s0 + (2 * k + 0.5) * hb)), int(round(s0 + (2 * k + 1.5) * hb))
            if b >= len(e): break
            out.append((e[a], e[b])); k += 1
            if e[a] < thr and e[b] < thr: break
        return out
    best = max((sum(abs(x - y) for x, y in slots(start + off * hb)), start + off * hb) for off in np.linspace(-0.3, 0.3, 13))
    s0 = best[1]; bits = []
    for x, y in slots(s0):
        if x > thr and y <= thr: bits.append(1)
        elif y > thr and x <= thr: bits.append(0)
        else: break
    if len(bits) < 2 or bits[0] != 1: return None                              # a start bit alone is a field transient
    return (t_from + s0 * dt, bits[1:], float(e.max()))

def reply_name(cmd, b):
    """Name a PICC frame from the PCD command it answers; returns (label, crc_applies)."""
    if cmd in ('REQA', 'WUPA'): return f'ATQA {int.from_bytes(b, "little"):04x}', False
    if cmd.startswith('ANTICOLL') and len(b) == 5:
        return f'UID {cmd[-3:]} ' + ('BCC ok' if b[0] ^ b[1] ^ b[2] ^ b[3] == b[4] else 'BCC BAD'), False
    if cmd.startswith('SELECT') and b: return f'SAK {b[0]:02x}' + (' cascade' if b[0] & 4 else ' ISO-DEP' if b[0] & 0x20 else ''), True
    if cmd.startswith('RATS'): return 'ATS', True
    return name('PICC', b), True

def name(d, b):
    if not b: return ''
    if d == 'PCD':
        if b == b'\x26': return 'REQA'
        if b == b'\x52': return 'WUPA'
        if b[0] in (0x93, 0x95, 0x97): return ('SELECT' if len(b) > 2 and b[1] == 0x70 else 'ANTICOLL') + f' CL{(b[0] - 0x91) // 2}'
        if b[:2] == b'\x50\x00': return 'HLTA'
        if b[0] == 0xE0: return f'RATS FSDI {b[1] >> 4} CID {b[1] & 15}'
    if (b[0] & 0xE2) == 0x02: return f'I-block bn {b[0] & 1}' + (' chaining' if b[0] & 0x10 else '')
    if (b[0] & 0xE6) == 0xA2: return ('R(NAK)' if b[0] & 0x10 else 'R(ACK)') + f' bn {b[0] & 1}'
    if (b[0] & 0xF7) == 0xC2: return 'S(DESELECT)'
    if (b[0] & 0xF7) == 0xF2: return 'S(WTX)'
    return ''

if __name__ == '__main__':
    v = np.load(sys.argv[1]); DT = float(sys.argv[2]); x0 = float(sys.argv[3]) if len(sys.argv) > 3 else 0.0
    bb, dt = baseband(v, DT); env = 2 * np.abs(bb)
    on = env > 0.3 * np.percentile(env, 99); carrier = np.median(env[on]) if on.any() else env.max()
    print(f'baseband dt {dt*1e9:.0f} ns, carrier {carrier*1e3:.0f} mV, field on {on.mean()*100:.0f}% of the record')
    d = np.diff(on.astype(np.int8)); ups, downs = np.flatnonzero(d == 1), np.flatnonzero(d == -1); gap = int(20e-6 / dt)
    fon = [u for u in ups if not np.any((downs < u) & (downs >= u - gap))]
    foff = [x for x in downs if not np.any((ups > x) & (ups <= x + gap))]
    for i in fon: print(f'{(x0 + i*dt)*1e3:9.3f} ms  field ON')
    pcd = pcd_frames(env, dt, carrier)
    quiet = bb[int(pcd[0][0] / dt) - int(400e-6 / dt):int(pcd[0][0] / dt) - int(50e-6 / dt)] if pcd else bb[:2000]
    m = np.arange(len(quiet)) * dt; noise = np.mean(np.abs(np.convolve(quiet * np.exp(-2j*np.pi*FS*m), np.ones(37)/37, 'same')))*2
    for i, (ts, te, bits) in enumerate(pcd):
        b, par, extra = to_bytes(bits)
        crc = '' if len(b) < 3 or name('PCD', b).startswith('ANTICOLL') else (' CRC ok' if crc_a(b[:-2]) == b[-2:] else ' CRC BAD')
        print(f'{(x0+ts)*1e3:9.3f} ms  PCD  {b.hex(" "):<40} {name("PCD", b):<22}{"" if par else " PARITY ERR"}{crc} {extra}')
        nxt = pcd[i + 1][0] if i + 1 < len(pcd) else ts + 0.2
        r = picc_frame(bb, dt, te + 60e-6, min(nxt, te + 100e-3) - 5e-6, noise)
        if r:
            t1, bits1, amp = r; b1, par1, extra1 = to_bytes(bits1)
            label, crc_on = reply_name(name('PCD', b), b1)
            crc1 = '' if len(b1) < 3 or not crc_on else (' CRC ok' if crc_a(b1[:-2]) == b1[-2:] else ' CRC BAD')
            print(f'{(x0+t1)*1e3:9.3f} ms  PICC {b1.hex(" "):<40} {label:<22}{"" if par1 else " PARITY ERR"}{crc1} {extra1}  (+{(t1-te)*1e6:.0f} us, sub {amp*1e3:.1f} mV)')
    for i in foff: print(f'{(x0 + i*dt)*1e3:9.3f} ms  field OFF')
