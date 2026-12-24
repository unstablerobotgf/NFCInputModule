#!/usr/bin/env python3
"""Host side of the NFC Input Module diagnostics interface (USB interface 4, protocol v0).

Frames both ways: [type u8][flags u8][len u16 LE][payload]. Needs pyusb plus a libusb backend
(Windows: WinUSB is bound automatically through MS OS 2.0; Linux: a udev rule for non-root access).

  diag.py info                 version, board, uptime, trace mask
  diag.py ping [n]             n round trips, reports latency
  diag.py bench [ms]           device streams 60-byte frames for ms; reports throughput and sequence gaps
  diag.py trace [mask] [secs]  live event log (mask: 1 RF, 2 field, 4 card, 8 CCID, 16 faults, 32 antenna; default 31)
  diag.py fault [drop=N] [crc=N] [flip=N] [delay=US] [count=N]
                               arm faults; odds N per 256 or 'always'; count = injections (default 1, 'forever')
  diag.py fault off | fault    disarm, or show what's armed
  diag.py record file [secs] [mask]  save the raw event stream (the web page can open it)
  diag.py antenna [ms] [secs] [hold] [fine] [gain=N]  antenna monitor every ms (default 20); 'hold' keeps
                               the field on; 'fine' = 9-bit calibration I/Q; gain = afe_gain_td 0-15
"""
import math, struct, sys, time
import usb.core, usb.util

VID, PID, IFACE = 0x1209, 0x0001, 4
PING, GET_INFO, SET_TRACE, STREAM_TEST, SET_FAULT, SET_MONITOR = 0x01, 0x02, 0x03, 0x04, 0x05, 0x06
PONG, INFO, TRACE_MASK, STREAM_DONE, FAULT_STATE, MONITOR_STATE, ERROR = 0x81, 0x82, 0x83, 0x84, 0x85, 0x86, 0x8F
PCD_TX, PICC_RX, FIELD, CARD, CCID, FAULT, ANTENNA, DROPPED, STREAM = 0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0xA6, 0xAE, 0xAF
FAULT_KINDS = {1: 'flipped byte {a} bit {b}', 2: 'CRC inverted', 3: 'TX delayed', 4: 'reply dropped'}
RX_CODES = {0: 'ok', 1: 'timeout', 2: 'no response', 3: 'collision', 4: 'RX error', 5: 'buffer too small', 6: 'external field', 7: 'chip'}
CCID_NAMES = {0x62: 'IccPowerOn', 0x63: 'IccPowerOff', 0x65: 'GetSlotStatus', 0x6F: 'XfrBlock', 0x6C: 'GetParameters',
              0x6D: 'ResetParameters', 0x61: 'SetParameters', 0x6B: 'Escape', 0x72: 'Abort',
              0x80: 'DataBlock', 0x81: 'SlotStatus', 0x82: 'Parameters', 0x83: 'Escape', 0x84: 'DataRateAndClock'}


class Diag:
    def __init__(self):
        self.dev = usb.core.find(idVendor=VID, idProduct=PID)
        if self.dev is None:
            sys.exit('NFC Input Module not found (1209:0001)')
        intf = self.dev.get_active_configuration()[(IFACE, 0)]
        usb.util.claim_interface(self.dev, IFACE)
        is_out = lambda e: usb.util.endpoint_direction(e.bEndpointAddress) == usb.util.ENDPOINT_OUT
        self.ep_out = usb.util.find_descriptor(intf, custom_match=is_out)
        self.ep_in = usb.util.find_descriptor(intf, custom_match=lambda e: not is_out(e))
        self.buf = b''
        self.send(SET_TRACE, struct.pack('<I', 0))  # stop events, then drain to a frame boundary
        while self._fill(200):
            pass
        self.buf = b''

    def send(self, kind, payload=b''):
        self.ep_out.write(struct.pack('<BBH', kind, 0, len(payload)) + payload)

    def _fill(self, timeout_ms):
        try:
            self.buf += bytes(self.ep_in.read(16384, timeout=timeout_ms))
            return True
        except usb.core.USBTimeoutError:
            return False

    def frames(self, timeout_ms=1000):
        """Yield (type, payload) until nothing arrives for timeout_ms."""
        while True:
            while len(self.buf) >= 4:
                kind, _, ln = struct.unpack_from('<BBH', self.buf)
                if len(self.buf) < 4 + ln:
                    break
                payload, self.buf = self.buf[4:4 + ln], self.buf[4 + ln:]
                yield kind, payload
            if not self._fill(timeout_ms):
                return

    def request(self, kind, payload, want, timeout_ms=2000):
        self.send(kind, payload)
        for k, p in self.frames(timeout_ms):
            if k == want:
                return p
            if k == ERROR:
                raise RuntimeError(f'device error: command {p[0]:#04x} code {p[1]}')
        raise TimeoutError(f'no reply to {kind:#04x}')


def fmt_event(k, p):
    t = struct.unpack_from('<I', p)[0] / 1000
    if k == PCD_TX:
        bits, flags = struct.unpack_from('<HB', p, 4)
        return f'{t:12.3f} ms  PCD  {p[7:].hex(" "):<40} {bits} bits' + (' +parity' if flags & 1 else '') + (' +crc' if flags & 2 else '')
    if k == PICC_RX:
        code, detail = p[4], p[5]
        extra = f' detail {detail:#04x}' if code in (3, 4, 7) else ''
        return f'{t:12.3f} ms  PICC {p[6:].hex(" "):<40} {RX_CODES.get(code, code)}{extra}'
    if k == FIELD:
        return f'{t:12.3f} ms  field {"ON" if p[4] else "OFF"}'
    if k == CARD:
        return f'{t:12.3f} ms  card {"IN  SAK %02x UID %s" % (p[5], p[6:].hex(" ")) if p[4] else "OUT"}'
    if k == CCID:
        d, typ, slot, seq = p[4:8]; hdr = p[8:11]; ln = struct.unpack_from('<H', p, 11)[0]
        arrow = 'host->rdr' if d == 0 else 'rdr->host'
        st = f' status {hdr[0]:02x} err {hdr[1]:02x}' if d else ''
        return f'{t:12.3f} ms  CCID {arrow} {CCID_NAMES.get(typ, hex(typ)):<14} seq {seq:3}{st} len {ln}: {p[13:].hex(" ")}'
    if k == FAULT:
        return f'{t:12.3f} ms  ** FAULT: ' + FAULT_KINDS.get(p[4], '?').format(a=p[5], b=p[6])
    if k == ANTENNA:
        flags, i, q, d1 = struct.unpack_from('<BhhB', p, 4)
        idr, vdr, vtx = struct.unpack_from('<HHH', p, 10)
        gain = f' td{p[16]}' if len(p) > 16 else ''
        if not flags & 2:
            iq = 'I/Q --'
        elif flags & 8:
            iq = f'fine I {i:4} Q {q:4} amp {math.hypot(i, q):6.1f} phase {math.degrees(math.atan2(q, i)):7.1f}{gain}'
        else:
            iq = f'I {i:4} Q {q:4} amp {math.hypot(i, q):6.1f} phase {math.degrees(math.atan2(q, i)):7.1f}{gain}'
        return (f'{t:12.3f} ms  ANT  field {"on " if flags & 1 else "off"} {iq}  regc {d1 & 0x7F:#04x}{" ILIM" if d1 & 0x80 else ""}'
                f'  I_DR {idr / 10:5.1f} mA  VDD_DR {vdr} mV  VDD_TX {vtx} mV' + ('' if flags & 4 else ' (rails bad)'))
    if k == DROPPED:
        return f'{t:12.3f} ms  !! {struct.unpack_from("<I", p, 4)[0]} events dropped (pipe full)'
    return f'type {k:#04x}: {p.hex(" ")}'


def main(argv):
    cmd = argv[1] if len(argv) > 1 else 'info'
    d = Diag()
    if cmd == 'info':
        p = d.request(GET_INFO, b'', INFO)
        proto, mask, up = struct.unpack_from('<BIQ', p)
        ver, board = p[13:].split(b'\0', 1)
        print(f'protocol {proto}, firmware {ver.decode()}, board {board.decode()}, uptime {up / 1e6:.1f} s, trace mask {mask:#x}')
    elif cmd == 'ping':
        n = int(argv[2]) if len(argv) > 2 else 100
        lat = []
        for i in range(n):
            t = time.perf_counter(); body = struct.pack('<I', i)
            assert d.request(PING, body, PONG) == body
            lat.append((time.perf_counter() - t) * 1e3)
        lat.sort()
        print(f'{n} pings ok: median {lat[n // 2]:.2f} ms, min {lat[0]:.2f}, max {lat[-1]:.2f}')
    elif cmd == 'bench':
        ms = int(argv[2]) if len(argv) > 2 else 2000
        d.send(STREAM_TEST, struct.pack('<H', ms))
        t0 = time.perf_counter(); frames = gaps = 0; nbytes = 0; last = -1
        for k, p in d.frames(3000):
            if k == STREAM:
                seq = struct.unpack_from('<I', p)[0]
                gaps += seq != last + 1; last = seq; frames += 1; nbytes += 4 + len(p)
                if p[4:] != bytes(range(56)):
                    gaps += 1
            elif k == STREAM_DONE:
                sent, us = struct.unpack('<II', p)
                dt = time.perf_counter() - t0
                print(f'{frames} frames received of {sent} sent, {gaps} sequence/pattern errors')
                print(f'{nbytes / dt / 1e3:.0f} kB/s at the host ({nbytes} B in {dt:.2f} s); device side {sent * 64 / us * 1e3:.0f} kB/s')
                return
        print(f'stream ended without STREAM_DONE after {frames} frames')
    elif cmd == 'fault':
        if len(argv) > 2:
            f = {'drop': 0, 'crc': 0, 'flip': 0, 'delay': 0, 'count': 1}
            if argv[2] != 'off':
                for a in argv[2:]:
                    k, v = a.split('=')
                    f[k] = {'always': 255, 'forever': 0xFFFF}.get(v) or int(v, 0)
            else:
                f['count'] = 0
            p = d.request(SET_FAULT, struct.pack('<BBBHH', f['drop'], f['crc'], f['flip'], f['delay'], f['count']), FAULT_STATE)
        else:
            p = d.request(SET_FAULT, b'', FAULT_STATE)
        drop, crc, flip, delay, left = struct.unpack('<BBBHH', p)
        print('faults disarmed' if left == 0 else
              f'armed: drop {drop}/256, crc {crc}/256, flip {flip}/256, delay {delay} us, injections left {"forever" if left == 0xFFFF else left}')
    elif cmd == 'record':
        path, secs = argv[2], float(argv[3]) if len(argv) > 3 else 10
        mask = int(argv[4], 0) if len(argv) > 4 else 0x1F
        d.request(SET_TRACE, struct.pack('<I', mask), TRACE_MASK)
        n, end = 0, time.time() + secs
        with open(path, 'wb') as f:
            try:
                while time.time() < end:
                    for k, p in d.frames(200):
                        f.write(struct.pack('<BBH', k, 0, len(p)) + p); n += 1
            finally:
                d.send(SET_TRACE, struct.pack('<I', 0))
        print(f'{n} events saved to {path}')
    elif cmd == 'antenna':
        ms = int(argv[2]) if len(argv) > 2 else 20
        secs = float(argv[3]) if len(argv) > 3 else 1e9
        opts = argv[4:]
        flags = ('hold' in opts) | ('fine' in opts) << 1
        gain = next((int(o[5:], 0) for o in opts if o.startswith('gain=')), 0xFF)
        d.request(SET_MONITOR, struct.pack('<HBB', ms, flags, gain), MONITOR_STATE)
        d.request(SET_TRACE, struct.pack('<I', 0x20 | 0x06), TRACE_MASK)
        end = time.time() + secs
        try:
            while time.time() < end:
                for k, p in d.frames(200):
                    print(fmt_event(k, p), flush=True)
                    if time.time() >= end:
                        break
        except KeyboardInterrupt:
            pass
        finally:
            d.send(SET_TRACE, struct.pack('<I', 0))
            d.send(SET_MONITOR, struct.pack('<HB', 0, 0))
    elif cmd == 'trace':
        mask = int(argv[2], 0) if len(argv) > 2 else 0x1F
        secs = float(argv[3]) if len(argv) > 3 else 1e9
        d.request(SET_TRACE, struct.pack('<I', mask), TRACE_MASK)
        end = time.time() + secs
        try:
            while time.time() < end:
                for k, p in d.frames(200):
                    print(fmt_event(k, p), flush=True)
        except KeyboardInterrupt:
            pass
        finally:
            d.send(SET_TRACE, struct.pack('<I', 0))
    else:
        print(__doc__)


if __name__ == '__main__':
    main(sys.argv)
