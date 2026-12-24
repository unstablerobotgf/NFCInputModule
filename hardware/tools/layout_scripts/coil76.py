"""Stretch AE1 from 30x50 to 30x76, move its terminals over R2/R3, redraw the feeds, pull the inner planes back."""
import sys, re, math
sys.path.insert(0, '/home/claude/fw'); exec(open('/home/claude/fw/router.py').read())
SRC, DST = sys.argv[1], sys.argv[2]
UP, DN, PADX, PLANE_Y = 10.2, 15.8, 6.75, 87.6
txt = open(SRC).read(); G = load_geom(SRC); X0, Y0 = G['x0'], G['y0']
netid = {name: nid for nid, name in re.findall(r'\(net (\d+) "([^"]*)"\)', txt[:txt.find('(footprint')])}
pad = {(p['ref'], p['num']): (p['c'][0] - X0, p['c'][1] - Y0) for p in G['pads']}
# 1. old feeds out
seg_re = re.compile(r'\n\t\(segment\n.*?\n\t\)', re.S)
txt = seg_re.sub(lambda m: '' if re.search(r'\(net (\d+)\)', m.group(0)).group(1) in (netid['Net-(AE1-Pad1)'], netid['Net-(AE1-Pad2)']) else m.group(0), txt)
# 2. coil footprint: stretch in y, slide the terminal/step-over group in x
i = txt.find('(property "Reference" "AE1"'); fs = txt.rfind('\n\t(footprint', 0, i); fe = txt.find('\n\t(footprint', i); fp = txt[fs:fe]
ax, ay = [float(v) for v in re.search(r'\(at ([\d.\-]+) ([\d.\-]+)', fp).groups()]
dxj = (X0 + PADX) - ax
def tr(x, y):
    if y > 0 and -0.05 <= x <= 3.3: x += dxj
    return x, (y - UP if y < 0 else y + DN)
def rep(m):
    x, y = tr(float(m.group(2)), float(m.group(3))); return f'({m.group(1)} {x:.6f} {y:.6f}'
head, body = fp[:fp.find('(fp_line')], fp[fp.find('(fp_line'):]
body = re.sub(r'\((start|end) ([\d.\-]+) ([\d.\-]+)', rep, body)
body = re.sub(r'(\(pad "\d".*?)\(at ([\d.\-]+) ([\d.\-]+)\)', lambda m: m.group(1) + '(at %.6f %.6f)' % tr(float(m.group(2)), float(m.group(3))), body, flags=re.S)
txt = txt[:fs] + head + body + txt[fe:]
# 3. inner planes: keep copper out from under the coil
n = 0
def zrep(m):
    global n
    z = m.group(0)
    if '"In1.Cu"' in z or '"In2.Cu"' in z:
        def yr(q):
            global n
            if abs(float(q.group(2)) - Y0 - 75.48) < 0.05: n += 1; return f'(xy {q.group(1)} {Y0 + PLANE_Y:.6f}'
            return q.group(0)
        z = re.sub(r'\(xy ([\d.\-]+) ([\d.\-]+)', yr, z)
    return z
txt = re.sub(r'\n\t\(zone\n.*?\n\t\)(?=\n\t\()', zrep, txt, flags=re.S)
# 4. short feeds, B.Cu 0.254 mm
p1 = (PADX, ay - Y0 + 25 + DN); p2 = (PADX, ay - Y0 + 19.999998 + DN); r3 = pad[('R3', '1')]; r2 = pad[('R2', '2')]
f1 = [r3, (r3[0], p1[1] + (p1[0] - r3[0])), p1]; f2 = [r2, (r2[0], p2[1] + (r2[0] - p2[0])), p2]
A = lambda x, y: (x + X0, y + Y0); add = ''
for pts, nm in ((f1, 'Net-(AE1-Pad1)'), (f2, 'Net-(AE1-Pad2)')):
    for a, b in zip(pts, pts[1:]): add += kseg('B.Cu', A(*a), A(*b), 0.254, netid[nm])
    print(nm, 'feed %.2f mm' % sum(math.dist(a, b) for a, b in zip(pts, pts[1:])))
txt = txt[:txt.rstrip().rfind(')')] + add + ')\n'; open(DST, 'w').write(txt)
print('plane vertices moved:', n)
