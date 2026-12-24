"""Drop the innermost turn of AE1 (5 -> 4 turns), move pad 2 to the new inner end, redraw its feed."""
import sys, re, math
sys.path.insert(0, '/home/claude/fw'); exec(open('/home/claude/fw/router.py').read())
SRC, DST = sys.argv[1], sys.argv[2]
txt = open(SRC).read(); G = load_geom(SRC); X0, Y0 = G['x0'], G['y0']
netid = {name: nid for nid, name in re.findall(r'\(net (\d+) "([^"]*)"\)', txt[:txt.find('(footprint')])}
r2 = [(p['c'][0] - X0, p['c'][1] - Y0) for p in G['pads'] if p['ref'] == 'R2' and p['num'] == '2'][0]
n2 = netid['Net-(AE1-Pad2)']
txt = re.sub(r'\n\t\(segment\n.*?\n\t\)', lambda m: '' if re.search(r'\(net (\d+)\)', m.group(0)).group(1) == n2 else m.group(0), txt, flags=re.S)
i = txt.find('(property "Reference" "AE1"'); fs = txt.rfind('\n\t(footprint', 0, i); fe = txt.find('\n\t(footprint', i); fp = txt[fs:fe]
ax, ay = [float(v) for v in re.search(r'\(at ([\d.\-]+) ([\d.\-]+)', fp).groups()]; ox, oy = ax - X0, ay - Y0
KILL = [(6.1, 13.47, 28.1, 13.47), (6.1, 81.47, 6.1, 13.47), (28.1, 13.47, 28.1, 81.47), (28.1, 81.47, 9.82, 81.47), (9.82, 81.47, 8.82, 80.47), (8.82, 80.47, 6.75, 80.47)]
def fl(m):
    v = [float(m.group(q)) for q in range(1, 5)]; loc = (v[0] + ox, v[1] + oy, v[2] + ox, v[3] + oy)
    if any(max(abs(a - b) for a, b in zip(loc, k)) < 0.02 for k in KILL): return ''
    if max(abs(a - b) for a, b in zip(loc, (8.41, 81.47, 6.1, 81.47))) < 0.02:      # last bottom run now ends on pad 2
        return m.group(0).replace(f'(end {m.group(3)} {m.group(4)})', f'(end {6.75 - ox:.6f} {m.group(4)})')
    return m.group(0)
fp2 = re.sub(r'\n\t\t\(fp_line\s*\(start ([\d.\-]+) ([\d.\-]+)\)\s*\(end ([\d.\-]+) ([\d.\-]+)\).*?\n\t\t\)', fl, fp, flags=re.S)
fp2 = re.sub(r'(\(pad "2".*?)\(at ([\d.\-]+) ([\d.\-]+)\)', lambda m: m.group(1) + f'(at {6.75 - ox:.6f} {81.47 - oy:.6f})', fp2, flags=re.S)
print('coil lines:', fp.count('(fp_line'), '->', fp2.count('(fp_line'))
txt = txt[:fs] + fp2 + txt[fe:]
p2 = (6.75, 81.47); f2 = [r2, (r2[0], p2[1] + (r2[0] - p2[0])), p2]; A = lambda x, y: (x + X0, y + Y0)
txt = txt[:txt.rstrip().rfind(')')] + ''.join(kseg('B.Cu', A(*a), A(*b), 0.254, n2) for a, b in zip(f2, f2[1:])) + ')\n'; open(DST, 'w').write(txt)
print('feed 2: %.2f mm' % sum(math.dist(a, b) for a, b in zip(f2, f2[1:])))
