"""v7 -> v8: AGD off ground with C33/C34, and a cleaner ~SLEEP route."""
import sys, re, uuid, math, os
sys.path.insert(0, '/home/claude/fw'); exec(open('/home/claude/fw/router.py').read())
SRC, DST = sys.argv[1], sys.argv[2]; X0, Y0 = 135.4875, 26.532
txt = open(SRC).read(); hdr_end = txt.find('(footprint')
netid = {name: nid for nid, name in re.findall(r'\(net (\d+) "([^"]*)"\)', txt[:hdr_end])}
# new net
nn = str(max(int(v) for v in netid.values()) + 1); last = list(re.finditer(r'\n\t\(net \d+ "[^"]*"\)', txt[:hdr_end]))[-1]
txt = txt[:last.end()] + f'\n\t(net {nn} "/AGD")' + txt[last.end():]; netid['/AGD'] = nn
def fpspan(t, ref):
    i = t.find(f'(property "Reference" "{ref}"'); return t.rfind('\n\t(footprint', 0, i), t.find('\n\t(footprint', i)
def padnet(fp, num, net):
    m = re.search(r'(\(pad "' + num + r'" .*?)\(net \d+ "[^"]*"\)', fp, re.S); return fp[:m.end(1)] + f'(net {netid[net]} "{net}")' + fp[m.end():]
a, b = fpspan(txt, 'U1'); txt = txt[:a] + padnet(txt[a:b], '23', '/AGD') + txt[b:]
# cut pin 23 from the exposed pad, and rip ~SLEEP
G = load_geom(SRC); A = lambda x, y: (x + X0, y + Y0); sl = netid['/~{SLEEP}']
def kill(m):
    s = m.group(0); net = re.search(r'\(net (\d+)\)', s).group(1)
    c = [float(v) for v in re.findall(r'\((?:start|end) ([\d.\-]+) ([\d.\-]+)\)', s)[0] + re.findall(r'\((?:start|end) ([\d.\-]+) ([\d.\-]+)\)', s)[1]] if '(segment' in s else None
    if c and net == netid['GND'] and abs(c[1] - Y0 - 99.37) < 0.02 and abs(c[3] - Y0 - 99.37) < 0.02 and 6.7 < min(c[0], c[2]) - X0 and max(c[0], c[2]) - X0 < 8.1: return ''
    return s
txt = re.sub(r'\n\t\((?:segment|via)\n.*?\n\t\)', kill, txt, flags=re.S)
# C33/C34: clones of C6 (vertical 0402), pad 2 = AGD, pad 1 = GND
for new, val, x in (('C33', '1uF', 11.75), ('C34', '10nF', 12.75)):
    a, b = fpspan(txt, 'C6'); fp = txt[a:b]
    fp = re.sub(r'\(uuid "[^"]+"\)', lambda m: f'(uuid "{uuid.uuid4()}")', fp).replace('(property "Reference" "C6"', f'(property "Reference" "{new}"')
    fp = re.sub(r'\(property "Value" "[^"]*"', f'(property "Value" "{val}"', fp, count=1); fp = re.sub(r'\n\t\t\(path "[^"]*"\)', '', fp)
    fp = re.sub(r'\(at ([\d.\-]+) ([\d.\-]+)( [\d.\-]+)?\)', lambda m: f'(at {X0 + x:.6f} {Y0 + 99.30:.6f}{m.group(3) or ""})', fp, count=1)
    fp = padnet(padnet(fp, '2', '/AGD'), '1', 'GND'); txt = txt[:b] + fp + txt[b:]
open(DST, 'w').write(txt)
# route the three nets
board = box(X0, Y0 + 1.0, X0 + 33.825, Y0 + 131.0); RES = 0.025
def join(net, w, pen=None, layers=('B.Cu', 'F.Cu'), first=None, wm=10.0):
    global PN_OVR, SLACK, txt
    for it in range(8):
        G = load_geom(DST); G['bx0'], G['by0'], G['bx1'], G['by1'] = X0, Y0, X0 + 33.825, Y0 + 131.0
        cs = sorted(components(G, net), key=len)
        if first:   # connect the component holding this ref first
            cs = sorted(cs, key=lambda c: (not any(it['kind'] == 'pad' and it['o']['ref'] == first for it in c), -len(c)))
            cs = cs[1:2] + cs[2:] + cs[:1] if len(cs) > 1 else cs
        if len(cs) == 1: return True
        Gr = dict(G); Gr['zones'] = [z for z in G['zones'] if not (z['net'] == 'GND' and z['g'].area < 200)]
        PN_OVR = pen; r = None
        for c in cs[:-1]:
            for SLACK in (0.005,):
                r = route(Gr, net, cs[-1], c, w, list(layers), [], board, win_margin=wm, via_cost=3.0)
            if r: break
        if not r: print('  FAIL', net); return False
        segs, vias = r
        add = ''.join(kseg(L, a_, b_, w, netid[net]) for L, a_, b_ in segs) + ''.join(kvia(v, netid[net]) for v in vias)
        txt = open(DST).read(); txt = txt[:txt.rstrip().rfind(')')] + add + ')\n'; open(DST, 'w').write(txt)
        print(f'  {net}: +{sum(math.dist(a_, b_) for _, a_, b_ in segs):.1f} mm, {len(vias)} vias')
    return False
ok = [join('/AGD', 0.1524), join('GND', 0.254)]
print('routed:', ok)
