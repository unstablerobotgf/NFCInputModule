import os
import sys, re, pickle, collections, math
sys.path.insert(0, '/home/claude/fw'); exec(open('/home/claude/fw/router.py').read())
SRC, DST = os.environ.get('SRC', '/home/claude/fw/m7s.kicad_pcb'), os.environ.get('DST', '/home/claude/fw/r7.kicad_pcb')
txt = open(SRC).read()
X0, Y0 = 135.4875, 26.532
A = lambda x, y: (x + X0, y + Y0)
netid = {name: nid for nid, name in re.findall(r'\(net (\d+) "([^"]*)"\)', txt[:txt.find('(footprint')])}

DMY = float(os.environ.get('DMY', '-2.2'))
# 1. drop the two +5V vias stranded under JP1 (they only met the ripped In1 trace)
def via_blocks(s):
    for m in re.finditer(r'\n\t\(via\n.*?\n\t\)', s, re.S): yield m
dropped = 0
for m in list(via_blocks(txt))[::-1]:
    b = m.group(0); at = re.search(r'\(at ([\d.\-]+) ([\d.\-]+)\)', b); n = re.search(r'\(net (\d+)\)', b).group(1)
    x, y = float(at.group(1)) - X0, float(at.group(2)) - Y0
    if n == netid['+5V'] and 12.3 <= x <= 13.4 and 95.3 + DMY <= y <= 97.6:
        txt = txt[:m.start()] + txt[m.end():]; dropped += 1
print('dropped stranded +5V vias:', dropped)

# 2. antenna feed pair, B.Cu 0.254 mm, 45-degree jogs staggered to keep 1.24 mm spacing
C1, C2 = 88.5, 89.25   # the two 45-degree runs: x + y = C; 0.53 mm pitch between them
f1 = [(6.3007, 89.32), (6.3007, C1 - 6.3007), (16.489, C1 - 16.489), (16.489, 70.28)]
f2 = [(7.3167, 89.32), (7.3167, C2 - 7.3167), (17.734, C2 - 17.734), (17.734, 65.305)]
new = []
for pts, nm in ((f1, 'Net-(AE1-Pad1)'), (f2, 'Net-(AE1-Pad2)')):
    for a, b in zip(pts, pts[1:]): new.append(kseg('B.Cu', A(*a), A(*b), 0.254, netid[nm]))
txt = txt[:txt.rstrip().rfind(')')] + ''.join(new) + ')\n'
open(DST, 'w').write(txt)

# 2b. put V1's own SPI fan-out/fan-in back: each ripped U1-to-U2 crossing segment, copied with each group's offset
ripped0 = pickle.load(open('/home/claude/fw/ripped7.pkl', 'rb'))
OFF = {'N': (-10.29, 13.41), 'M': (2.24, 0.0)}
SPI_N = {netid[n] for n in ('/SPI1_SCK', '/SPI1_MOSI', '/SPI1_MISO', '/SPI1_NSS', '/NFC_RST', '/NFC_IRQ')}
Gt = load_geom(DST); cand = []
for nid, k, blk in ripped0:
    nid = str(nid)
    if k != 'NM' or nid not in SPI_N: continue
    (x1, y1), (x2, y2) = [(float(a), float(b)) for a, b in re.findall(r'\((?:start|end) ([\d.\-]+) ([\d.\-]+)\)', blk)]
    w = float(re.search(r'\(width ([\d.]+)\)', blk).group(1)); L = re.search(r'\(layer "([^"]+)"\)', blk).group(1)
    for g, (dx, dy) in OFF.items():
        if g != 'N': continue
        a, b = (x1 + dx, y1 + dy), (x2 + dx, y2 + dy)
        geo = LineString([a, b]).buffer(w / 2, 8); nm = [n for n, i in netid.items() if i == nid][0]
        Gz = dict(Gt); Gz['zones'] = []   # V1 ran these through the local pour outline; refill carves around them as in V1
        hit = [o for o in obstacles(Gz, nm, L, []) if o.distance(geo) < CLR - 1e-6]
        if hit: print(f'  skip {g}-copy of {nm}: {min(o.distance(geo) for o in hit):.3f} mm to other copper'); continue
        cand.append(kseg(L, a, b, w, nid))
txt = open(DST).read(); txt = txt[:txt.rstrip().rfind(')')] + ''.join(cand) + ')\n'; open(DST, 'w').write(txt)
print('restored V1 SPI escape pieces:', len(cand))

# 2a. SPI bus under U2, built as six parallel lanes (0.28 mm pitch): pad, 45 down-left, west jog, long 45 run
if os.environ.get('LANES', '1') == '1':
    Gl = load_geom(DST); pd = {p['net']: (p['c'][0] - X0, p['c'][1] - Y0) for p in Gl['pads'] if p['ref'] == 'U2'}
    CA, CB, H0, XE = [float(v) for v in os.environ.get('LANEP', '115.55,118.40,100.0,11.5').split(',')]
    lanes = []; YW = float(os.environ.get('YW', '104.75'))
    def snap(nm, x, y):   # exact free end of V1's U1-side fan-out
        e = min((e for s in Gl['segs'] if s['net'] == nm for e in (s['a'], s['b'])), key=lambda e: math.dist(e, A(x, y)))
        return (e[0] - X0, e[1] - Y0)
    ENDS = {'/NFC_RST': (5.30, 104.45), '/SPI1_NSS': (5.17, 104.76), '/SPI1_MOSI': (5.05, 105.06), '/SPI1_MISO': (4.0, 104.45)}
    for k, nm in enumerate(('/NFC_RST', '/SPI1_NSS', '/SPI1_MOSI', '/SPI1_MISO', '/SPI1_SCK', '/NFC_IRQ')):
        x, y = pd[nm]; cb = CB + 0.3952 * k; ca = CA + 0.3952 * k; h = H0 + 0.2794 * k; yk = YW + 0.2794 * k
        pts = [(x, y), (x, cb - x), (cb - h, h), (ca - h, h), (ca - yk, yk)]
        if nm in ENDS:
            ex, ey = snap(nm, *ENDS[nm])
            if nm == '/SPI1_MISO': pts += [(ex + 0.30, yk), (ex, yk - 0.30), (ex, ey)]     # stub points south: down, chamfer, east
            else: pts += [(ex + (yk - ey), yk), (ex, ey)]                                   # stub points south-east: continue it
        elif nm == '/SPI1_SCK':   # leave V1's west vertical early and slide into the lane on B.Cu (no extra via on the clock)
            sx, sy = snap(nm, 2.67, 107.0); jy = yk - 1.0
            pts += [(sx + 1.0, yk), (sx, jy)]; trim = (sx, sy, jy)
        else:                      # IRQ crosses SCK once: via, short F.Cu run, via
            ex, ey = snap(nm, 3.57, 104.46); v1 = (ex - 0.12, ey + 0.44); v2 = (6.3, yk + 0.30)
            pts += [(6.6, yk), v2]
            for a, b in (((ex, ey), (ex - 0.12, ey + 0.12)), ((ex - 0.12, ey + 0.12), v1)): lanes.append(kseg('B.Cu', A(*a), A(*b), 0.1524, netid[nm]))
            fx = v1[0] + (v2[1] - v1[1])
            for a, b in ((v1, (fx, v2[1])), ((fx, v2[1]), v2)): lanes.append(kseg('F.Cu', A(*a), A(*b), 0.1524, netid[nm]))
            lanes += [kvia(A(*v1), netid[nm]), kvia(A(*v2), netid[nm])]
        for a, b in zip(pts, pts[1:]): lanes.append(kseg('B.Cu', A(*a), A(*b), 0.1524, netid[nm]))
    t3 = open(DST).read()
    # shorten V1's SCK vertical so nothing dangles below the new junction
    sx, sy, jy = trim
    for m in re.finditer(r'\n\t\(segment\n\t\t\(start ([\d.\-]+) ([\d.\-]+)\)\n\t\t\(end ([\d.\-]+) ([\d.\-]+)\)', t3):
        v = [float(m.group(q)) for q in range(1, 5)]
        if abs(v[0] - X0 - sx) < 1e-3 and abs(v[2] - X0 - sx) < 1e-3 and (abs(v[1] - Y0 - sy) < 1e-3 or abs(v[3] - Y0 - sy) < 1e-3):
            q = 2 if abs(v[1] - Y0 - sy) < 1e-3 else 4
            t3 = t3[:m.start(q)] + f'{Y0 + jy:.6f}' + t3[m.end(q):]; break
    else: print('SCK trim: segment not found')
    t3 = t3[:t3.rstrip().rfind(')')] + ''.join(lanes) + ')\n'; open(DST, 'w').write(t3)
if os.environ.get('STOP'): sys.exit(0)
# 2c. reserve an exit at every SPI stub's free end so an earlier net cannot seal a later neighbour in
RSV = float(os.environ.get('RSV', '0.60'))
Gq = load_geom(DST); reserve = []
for s in Gq['segs']:
    if s['net'] not in ('/SPI1_SCK', '/SPI1_MOSI', '/SPI1_MISO', '/SPI1_NSS', '/NFC_RST', '/NFC_IRQ'): continue
    for e in (s['a'], s['b']):
        P = Point(e).buffer(0.01)
        touch = any(t is not s and t['net'] == s['net'] and t['layer'] == s['layer'] and t['g'].intersects(P) for t in Gq['segs']) or \
                any(p['net'] == s['net'] and s['layer'] in p['layers'] and p['g'].intersects(P) for p in Gq['pads'])
        if not touch:   # virtual continuation of the stub in its own direction
            o = s['b'] if e is s['a'] else s['a']; L_ = math.dist(o, e) or 1.0
            f = (e[0] + (e[0] - o[0]) / L_ * RSV, e[1] + (e[1] - o[1]) / L_ * RSV)
            reserve.append((s['layer'], s['net'], LineString([e, f]).buffer(s['w'] / 2, 8)))
print('reserved stub exits:', len(reserve))
# 3. route every split net
ripped = pickle.load(open('/home/claude/fw/ripped7.pkl', 'rb'))
wid = collections.defaultdict(float)
for nid, k, blk in ripped:
    w = float(re.search(r'\(width ([\d.]+)\)', blk).group(1)); wid[nid] = max(wid[nid], w)
G = load_geom(DST)
G['bx0'], G['by0'], G['bx1'], G['by1'] = X0, Y0, X0 + 33.825, Y0 + 131.0
board = box(X0, Y0 + 1.0, X0 + 33.825, Y0 + 131.0)       # notch end has no routing anyway
extra = []; added = []; fails = []
try: extra += reserve
except NameError: pass
import os
PRI = os.environ.get('PRI', "/SPI1_SCK,/SPI1_MOSI,/SPI1_MISO,/SPI1_NSS,/NFC_RST,/NFC_IRQ,/USB_DP,/USB_DN,Net-(U2-PA13),Net-(U2-PA14)").split(',')
order = PRI + ([] if os.environ.get('ONLY') else sorted(n for n in set(G['nets'].values()) if n and n not in PRI))
for net in order:
    comps = components(G, net)
    if len(comps) < 2: continue
    nid = netid[net]; w = wid.get(nid, 0.152) or 0.152
    layers = ['B.Cu', 'F.Cu', 'In1.Cu'] if net == '+5V' else ['B.Cu', 'F.Cu']
    if net in ('GND', '+3V3'): layers = ['B.Cu', 'F.Cu']
    # greedy: grow from the largest component, join nearest remaining one each time
    comps.sort(key=lambda c: -len(c))
    main = comps[0]; rest = comps[1:]
    while rest:
        mg = unary_union([it['g'] for it in main if it['kind'] != 'zone'])
        rest.sort(key=lambda c: mg.distance(unary_union([it['g'] for it in c if it['kind'] != 'zone'])))
        c = rest.pop(0)
        SLACK = 0.005 if net in ('/SPI1_SCK', '/SPI1_MOSI', '/SPI1_MISO', '/SPI1_NSS', '/NFC_RST', '/NFC_IRQ') else None
        RES = 0.025 if net in ('/SPI1_SCK', '/SPI1_MOSI', '/SPI1_MISO', '/SPI1_NSS', '/NFC_RST', '/NFC_IRQ') else 0.05
        PN_OVR = {'B.Cu': 4.0, 'F.Cu': 1.0} if net in os.environ.get('FNETS', '').split(',') else None
        r = None
        for ww in ([w, 0.254, 0.152] if w > 0.254 else [w, 0.152]):
            Gr = G
            if RES < 0.05:   # SPI bus: may cross small local GND pours; refill carves around the track (checked after)
                Gr = dict(G); Gr['zones'] = [z for z in G['zones'] if not (z['net'] == 'GND' and z['g'].area < 200)]
            al = None
            for SLACK in ((0.005, 0.0) if RES < 0.05 else (None,)):
                r = route(Gr, net, main, c, ww, layers, extra, board, win_margin=16.0, align=al)
                if r:   # exact clearance gate on the new copper
                    obsL = {L: obstacles(Gr, net, L, extra) for L in layers}
                    worst = min([min((o.distance(LineString([a, b]).buffer(ww / 2, 8)) for o in obsL[L]), default=9) for L, a, b in r[0]] +
                                [min((o.distance(Point(v).buffer(VIA_D / 2, 16)) for L in LAYERS for o in obstacles(Gr, net, L, extra)), default=9) for v in r[1]])
                    if worst < CLR - 1e-4: print(f'  {net}: slack {SLACK} route rejected, {worst:.3f} mm'); r = None; continue
                    break
            if r: w_used = ww; break
        if not r and RES < 0.05:   # last resort for the SPI bus: allow a hop through the In1 (+3V3) plane
            for SLACK in (0.005, 0.0):
                r = route(Gr, net, main, c, 0.1524, ['B.Cu', 'F.Cu', 'In1.Cu'], extra, board, win_margin=16.0, align=al)
                if r:
                    worst = min([min((o.distance(LineString([a, b]).buffer(0.0762, 8)) for o in obstacles(Gr, net, L, extra)), default=9) for L, a, b in r[0]] +
                                [min((o.distance(Point(v).buffer(VIA_D / 2, 16)) for L in LAYERS for o in obstacles(Gr, net, L, extra)), default=9) for v in r[1]])
                    if worst < CLR - 1e-4: r = None; continue
                    w_used = 0.1524; print(f'  {net}: used In1 fallback'); break
        if not r: fails.append(net); print('  FAIL', net); main = main + c; continue
        segs, vias = r
        for L, a, b in segs:
            added.append(kseg(L, a, b, w_used, nid)); g = LineString([a, b]).buffer(w_used / 2, 8)
            extra.append((L, net, g)); main.append(dict(kind='seg', L={L}, g=g, o=dict(layer=L, a=a, b=b, w=w_used)))
        for v in vias:
            added.append(kvia(v, nid)); g = Point(v).buffer(VIA_D / 2, 16)
            for L in LAYERS: extra.append((L, net, g))
            main.append(dict(kind='via', L=set(LAYERS), g=g, o=dict(c=v)))
        main = main + c
        L_tot = sum(math.dist(a, b) for _, a, b in segs)
        print(f'  routed {net:16s} w={w_used}  {len(segs)} segs, {len(vias)} vias, {L_tot:.1f} mm')
txt = open(DST).read()
txt = txt[:txt.rstrip().rfind(')')] + ''.join(added) + ')\n'
open(DST, 'w').write(txt)
print('fails:', fails)
