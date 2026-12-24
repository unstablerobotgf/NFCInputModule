"""Board resync with the rev 2 RF network: R2/R3 to 0603, add trim caps C37/C38, update values, redraw feeds."""
import sys, re, uuid, math
sys.path.insert(0, '/home/claude/fw'); exec(open('/home/claude/fw/router.py').read())
SRC, DST = sys.argv[1], sys.argv[2]
txt = open(SRC).read(); X0, Y0 = 135.4875, 26.532
netid = {name: nid for nid, name in re.findall(r'\(net (\d+) "([^"]*)"\)', txt[:txt.find('(footprint')])}
def fpspan(t, ref):
    i = t.find(f'(property "Reference" "{ref}"'); return t.rfind('\n\t(footprint', 0, i), t.find('\n\t(footprint', i)
def setval(t, ref, val):
    a, b = fpspan(t, ref); fp = re.sub(r'\(property "Value" "[^"]*"', f'(property "Value" "{val}"', t[a:b], count=1); return t[:a] + fp + t[b:]
for ref, val in {'C3': '220pF', 'C4': '220pF', 'C5': '43pF', 'C6': '43pF', 'C7': '100pF', 'C8': '100pF', 'C10': '220pF', 'C11': '220pF', 'R2': '2.8R', 'R3': '2.8R'}.items(): txt = setval(txt, ref, val)
# R2/R3: 0402 -> 0603 (pads 0.8 x 0.95 at +-0.825), node-side pad stays where it was
for ref, x in (('R3', 6.25), ('R2', 7.37)):
    a, b = fpspan(txt, ref); fp = txt[a:b]
    fp = fp.replace('R_0402_1005Metric', 'R_0603_1608Metric').replace('0402 (1005 Metric)', '0603 (1608 Metric)')
    fp = re.sub(r'\(at [\d.\-]+ [\d.\-]+( [\d.\-]+)?\)', lambda m: f'(at {X0 + x:.6f} {Y0 + 89.645:.6f}{m.group(1) or ""})', fp, count=1)
    fp = re.sub(r'(\(fp_line\s*\(start )([\d.\-]+) ([\d.\-]+)(\)\s*\(end )([\d.\-]+) ([\d.\-]+)', lambda m: f'{m.group(1)}{float(m.group(2))*1.6:.4f} {float(m.group(3))*1.55:.4f}{m.group(4)}{float(m.group(5))*1.6:.4f} {float(m.group(6))*1.55:.4f}', fp)
    fp = fp.replace('(at -0.51 0', '(at -0.825 0').replace('(at 0.51 0', '(at 0.825 0').replace('(size 0.54 0.64)', '(size 0.8 0.95)')
    txt = txt[:a] + fp + txt[b:]
# C37/C38: clones of C8/C7 one row up, unpopulated
for new, old in (('C37', 'C8'), ('C38', 'C7')):
    a, b = fpspan(txt, old); fp = txt[a:b]
    fp = re.sub(r'\(uuid "[^"]+"\)', lambda m: f'(uuid "{uuid.uuid4()}")', fp)
    fp = fp.replace(f'(property "Reference" "{old}"', f'(property "Reference" "{new}"'); fp = re.sub(r'\(property "Value" "[^"]*"', '(property "Value" "5.6pF"', fp, count=1)
    fp = re.sub(r'\n\t\t\(path "[^"]*"\)', '', fp); fp = re.sub(r'\(attr smd[^)]*\)', '(attr smd dnp)', fp)
    fp = re.sub(r'\(at ([\d.\-]+) ([\d.\-]+)( [\d.\-]+)?\)', lambda m: f'(at {m.group(1)} {float(m.group(2)) - 1.06:.6f}{m.group(3) or ""})', fp, count=1)
    txt = txt[:b] + fp + txt[b:]
# old feeds out, new feeds and trim-cap links in
ids = (netid['Net-(AE1-Pad1)'], netid['Net-(AE1-Pad2)'])
txt = re.sub(r'\n\t\(segment\n.*?\n\t\)', lambda m: '' if re.search(r'\(net (\d+)\)', m.group(0)).group(1) in ids else m.group(0), txt, flags=re.S)
open(DST, 'w').write(txt); G = load_geom(DST)
pad = {(p['ref'], p['num']): (p['c'][0] - X0, p['c'][1] - Y0) for p in G['pads']}; A = lambda x, y: (x + X0, y + Y0); add = ''
for (r, n), ae, nm in ((('R3', '1'), '1', 'Net-(AE1-Pad1)'), (('R2', '2'), '2', 'Net-(AE1-Pad2)')):
    s, e = pad[(r, n)], pad[('AE1', ae)]; pts = [s, (s[0], e[1] + abs(s[0] - e[0])), e]
    add += ''.join(kseg('B.Cu', A(*a), A(*b), 0.254, netid[nm]) for a, b in zip(pts, pts[1:])); print(nm, 'feed %.2f mm' % sum(math.dist(a, b) for a, b in zip(pts, pts[1:])))
for new, old in (('C37', 'C8'), ('C38', 'C7')):
    for n in ('1', '2'):
        net = [p['net'] for p in G['pads'] if p['ref'] == old and p['num'] == n][0]
        add += kseg('B.Cu', A(*pad[(new, n)]), A(*pad[(old, n)]), 0.254, netid[net])
txt = txt[:txt.rstrip().rfind(')')] + add + ')\n'; open(DST, 'w').write(txt)
