# DHO802 over USBTMC: arm a deep single capture on the field-on edge, then fetch CH1 as volts.
import sys, time, numpy as np, pyvisa

def open_scope():
    rm = pyvisa.ResourceManager('@py')
    s = rm.open_resource([x for x in rm.list_resources() if 'USB0::6833' in x][0])
    s.timeout = 60000; s.chunk_size = 1 << 20
    return s

def arm(s, scale=5e-3, level=0.3, mdepth='25M'):
    for c in (':STOP', ':CHANnel1:DISPlay ON', ':CHANnel1:SCALe 0.5', ':CHANnel1:OFFSet 0', ':CHANnel1:COUPling DC',
              f':ACQuire:MDEPth {mdepth}', f':TIMebase:SCALe {scale}', f':TIMebase:OFFSet {4 * scale}',  # trigger near the left edge
              ':TRIGger:MODE EDGE', ':TRIGger:EDGE:SOURce CHAN1', ':TRIGger:EDGE:SLOPe POSitive', f':TRIGger:EDGE:LEVel {level}',
              ':TRIGger:SWEep SINGle', ':SINGle'):
        s.write(c)
    time.sleep(1.0)
    return {q: s.query(q).strip() for q in (':ACQuire:SRATe?', ':ACQuire:MDEPth?', ':TIMebase:SCALe?', ':TRIGger:STATus?')}

def wait_stop(s, timeout=10):
    t0 = time.time()
    while time.time() - t0 < timeout:
        if s.query(':TRIGger:STATus?').strip() == 'STOP':
            return True
        time.sleep(0.2)
    return False

def fetch(s, chunk=1_000_000):
    s.write(':WAVeform:SOURce CHAN1'); s.write(':WAVeform:MODE RAW'); s.write(':WAVeform:FORMat WORD')
    # The preamble reports the last STARt..STOP window, so reset it; the record length is the memory depth.
    n = int(float(s.query(':ACQuire:MDEPth?'))); s.write(':WAVeform:STARt 1'); s.write(f':WAVeform:STOP {n}')
    pre = [float(x) for x in s.query(':WAVeform:PREamble?').split(',')]
    xinc, xorg, yinc, yorg, yref = pre[4], pre[5], pre[7], pre[8], pre[9]
    out = np.empty(n, np.uint16); i = 0
    while i < n:
        j = min(i + chunk, n)
        s.write(f':WAVeform:STARt {i + 1}'); s.write(f':WAVeform:STOP {j}')
        blk = s.query_binary_values(':WAVeform:DATA?', datatype='H', container=np.array)
        out[i:i + len(blk)] = blk; i += len(blk)
        if len(blk) == 0: break
    v = (out[:i].astype(np.float32) - yref - yorg) * yinc
    return v, xinc, xorg, pre

if __name__ == '__main__':
    s = open_scope()
    if sys.argv[1] == 'arm':
        print(arm(s, float(sys.argv[2]) if len(sys.argv) > 2 else 5e-3))
    else:
        print('stopped' if wait_stop(s) else 'NOT TRIGGERED'); t = time.time()
        v, dt, x0, pre = fetch(s)
        np.save(sys.argv[2], v); print(f'{len(v)} pts dt {dt*1e9:.3f} ns x0 {x0*1e3:.3f} ms fetch {time.time() - t:.1f} s  vmin {v.min():.3f} vmax {v.max():.3f}')
        print('preamble', pre)
