"""Rigid-translate the NFC and MCU groups on the KiCad 9 board by editing the text in place."""
import re, json, sys
SRC = '/home/claude/pcb/board.kicad_pcb'
DST = sys.argv[1] if len(sys.argv) > 1 else '/home/claude/fw/moved.kicad_pcb'
txt = open(SRC).read()
X0, Y0 = 135.4875, 26.532
FP = json.load(open('/home/claude/fw/fp.json'))
NFC = ['U1', 'Y1', 'L1', 'L2', 'R2', 'R3', 'FB1', 'C31', 'C32'] + [f'C{i}' for i in range(3, 24)]
MCU = ['U2', 'R4', 'R1', 'D1', 'D2', 'D5', 'C1', 'C2', 'JP1', 'JP2', 'TP1', 'TP2', 'TP3', 'TP4'] + [f'C{i}' for i in range(24, 31)]
DN = (-10.29, 13.41)   # NFC offset (mm): into the empty left strip of the 1.2 mm band
import os
DMY = float(os.environ.get('DMY', '-2.2'))
DM = (2.24, DMY)       # MCU group offset (mm): right, and up to open a channel under U2
LOW = ['R1', 'D5', 'C1', 'C2', 'D1', 'D2']; YSPLIT = 101.9   # cluster under U2 keeps its V1 height
def bbox(refs, m=0.6):
    b = [FP[r]['bb'] for r in refs]
    return [min(x[0] for x in b) - m, min(x[1] for x in b) - m, max(x[2] for x in b) + m, max(x[3] for x in b) + m]
BN = bbox(NFC)
MBOXES = [bbox(['U2', 'R4', 'R1', 'D1', 'D2', 'D5', 'C1', 'C2'] + [f'C{i}' for i in range(24, 31)]),
          [23.75, 93.2, 26.6, 102.6],         # SWD pad column (top side) and its vias
          [8.4, 94.4, 12.6, 102.4]]           # JP1/JP2 and their vias
def inbox(p, B): return B[0] <= p[0] <= B[2] and B[1] <= p[1] <= B[3]
def grp(x, y):
    p = (x - X0, y - Y0)
    if inbox(p, BN): return 'N'
    if any(inbox(p, B) for B in MBOXES): return 'L' if (inbox(p, MBOXES[0]) and p[1] > YSPLIT) else 'M'
    return 'O'
BM = MBOXES[0]
OFF = {'N': DN, 'M': DM, 'L': (DM[0], 0.0), 'O': (0, 0)}

def top_children(s):
    """Yield (start, end) spans of the top-level children of the root list."""
    depth = 0; i = 0; n = len(s); start = None; instr = False
    while i < n:
        c = s[i]
        if instr:
            if c == '\\': i += 2; continue
            if c == '"': instr = False
        elif c == '"': instr = True
        elif c == '(':
            depth += 1
            if depth == 2: start = i
        elif c == ')':
            if depth == 2: yield start, i + 1
            depth -= 1
        i += 1

num = r'(-?\d+(?:\.\d+)?)'
def shift_xy(block, keys, dx, dy, only_first=False):
    pat = re.compile(r'\((' + '|'.join(keys) + r')\s+' + num + r'\s+' + num)
    cnt = [0]
    def rep(m):
        if only_first and cnt[0]: return m.group(0)
        cnt[0] += 1
        return f'({m.group(1)} {float(m.group(2)) + dx:.6f} {float(m.group(3)) + dy:.6f}'
    return pat.sub(rep, block)

def ref_of(block):
    m = re.search(r'\(property\s+"Reference"\s+"([^"]+)"', block)
    return m.group(1) if m else None

REROUTE = {'MN', 'NM', 'NO', 'ON'}     # links whose both ends move differently, or NFC to fixed: rip up
out = []; last = 0; log = {'fp': 0, 'seg': 0, 'via': 0, 'zone': 0, 'stretched': 0, 'ripped': []}
for a, b in top_children(txt):
    blk = txt[a:b]; kind = blk[1:blk.find(' ', 1) if ' ' in blk[1:20] else None].strip().split('\n')[0].split('\t')[0]
    kind = re.match(r'\((\w+)', blk).group(1)
    new = blk
    if kind == 'footprint':
        r = ref_of(blk)
        g = 'N' if r in NFC else ('L' if r in LOW else ('M' if r in MCU else None))
        if g:
            dx, dy = OFF[g]
            # the footprint's own placement is its first (at ...); pads/properties are relative
            new = shift_xy(blk, ['at'], dx, dy, only_first=True); log['fp'] += 1
    elif kind in ('segment', 'arc'):
        pts = re.findall(r'\((start|mid|end)\s+' + num + r'\s+' + num, blk)
        gs = {k: grp(float(x), float(y)) for k, x, y in pts}
        key = gs['start'] + gs['end']
        if key in ('NN', 'MM', 'LL'):
            dx, dy = OFF[key[0]]; new = shift_xy(blk, ['start', 'mid', 'end'], dx, dy); log['seg'] += 1
        elif key[0] != key[1]:
            net = re.search(r'\(net\s+(\d+)', blk).group(1)
            log['ripped'].append((net, key, blk)); new = ''
    elif kind == 'via':
        m = re.search(r'\(at\s+' + num + r'\s+' + num, blk)
        g = grp(float(m.group(1)), float(m.group(2)))
        if g != 'O': new = shift_xy(blk, ['at'], *OFF[g]); log['via'] += 1
    elif kind == 'zone':
        pts = re.findall(r'\(xy\s+' + num + r'\s+' + num, blk.split('(filled_polygon')[0])
        xs = [float(p[0]) - X0 for p in pts]; ys = [float(p[1]) - Y0 for p in pts]
        bb = [min(xs), min(ys), max(xs), max(ys)]
        g = None
        for gg, B in [('N', BN)] + [('M', b) for b in MBOXES]:
            if bb[0] >= B[0] - 0.5 and bb[2] <= B[2] + 0.5 and bb[1] >= B[1] - 0.5 and bb[3] <= B[3] + 1.0: g = gg; break
        if g:
            new = shift_xy(blk, ['xy'], *OFF[g]); log['zone'] += 1
        # stale fills on every zone are dropped; KiCad refills on 'B'
        new = re.sub(r'\n\s*\(filled_polygon.*?\n\t\t\)', '', new, flags=re.S) if '(filled_polygon' in new else new
    out.append(txt[last:a]); out.append(new); last = b
out.append(txt[last:])
res = ''.join(out)
# remove empty lines left behind by ripped items
res = re.sub(r'\n[ \t]*\n', '\n', res)
open(DST, 'w').write(res)
print({k: (v if k != 'ripped' else len(v)) for k, v in log.items()})
import pickle
pickle.dump([(n, k, b) for n, k, b in log['ripped']], open('/home/claude/fw/ripped7.pkl', 'wb'))
print('ripped nets:', sorted(set(n for n, _, _ in log['ripped'])))
