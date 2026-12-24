import os
"""Small grid A* router for the moved NFC board: joins split nets on B.Cu/F.Cu (+In1 for +5V), writes KiCad 9 tracks."""
import sys, math, heapq, uuid, re, json
import numpy as np
from PIL import Image, ImageDraw
from shapely.geometry import Point, LineString, Polygon, box
from shapely.ops import unary_union
sys.path.insert(0, '/home/claude/fw'); exec(open('/home/claude/fw/geom.py').read())

SLACK = None  # explicit raster margin; None means one grid cell
RES = 0.05; CLR = 0.127; EDGE = 0.30
VIA_D, VIA_DR = 0.508, 0.254
LAYERS = ['B.Cu', 'F.Cu', 'In1.Cu', 'In2.Cu']

def components(G, net):
    """Union-find over copper items of one net; returns list of lists of items (dict with layer set, geom)."""
    items = []
    for p in G['pads']:
        if p['net'] == net: items.append(dict(kind='pad', L=set(p['layers']), g=p['g'], o=p))
    for s in G['segs']:
        if s['net'] == net: items.append(dict(kind='seg', L={s['layer']}, g=s['g'], o=s))
    for v in G['vias']:
        if v['net'] == net: items.append(dict(kind='via', L=set(LAYERS), g=v['g'], o=v))
    for z in G['zones']:
        if z['net'] == net: items.append(dict(kind='zone', L=set(z['layers']), g=z['g'], o=z))
    par = list(range(len(items)))
    def f(i):
        while par[i] != i: par[i] = par[par[i]]; i = par[i]
        return i
    for i in range(len(items)):
        for j in range(i + 1, len(items)):
            a, b = items[i], items[j]
            if a['kind'] == 'zone' and b['kind'] == 'zone': continue
            if a['L'] & b['L'] and a['g'].intersects(b['g']): par[f(i)] = f(j)
    comps = {}
    for i, it in enumerate(items): comps.setdefault(f(i), []).append(it)
    # a component made only of a zone with nothing else is irrelevant
    return [c for c in comps.values() if any(it['kind'] != 'zone' for it in c)]

class Grid:
    def __init__(self, G, win):
        self.G = G; self.x0, self.y0, self.x1, self.y1 = win
        self.W = int(math.ceil((self.x1 - self.x0) / RES)) + 1; self.H = int(math.ceil((self.y1 - self.y0) / RES)) + 1
    def to_px(self, x, y): return ((x - self.x0) / RES, (y - self.y0) / RES)
    def ij(self, x, y): return (int(round((x - self.x0) / RES)), int(round((y - self.y0) / RES)))
    def xy(self, i, j): return (self.x0 + i * RES, self.y0 + j * RES)
    def raster(self, geoms):
        im = Image.new('1', (self.W, self.H), 0); d = ImageDraw.Draw(im)
        for g in geoms:
            if g.is_empty: continue
            for poly in getattr(g, 'geoms', [g]):
                if poly.geom_type != 'Polygon': continue
                d.polygon([self.to_px(x, y) for x, y in poly.exterior.coords], fill=1)
                for h in poly.interiors: d.polygon([self.to_px(x, y) for x, y in h.coords], fill=0)
        return np.array(im, dtype=bool)

def obstacles(G, net, layer, extra):
    """Copper of other nets (and no-net copper) on a layer."""
    out = []
    for p in G['pads']:
        if layer in p['layers'] and p['net'] != net: out.append(p['g'])
    for s in G['segs']:
        if s['layer'] == layer and s['net'] != net: out.append(s['g'])
    for v in G['vias']:
        if v['net'] != net: out.append(v['g'])
    for z in G['zones']:   # small local pours of other nets are solid copper after refill; planes are not obstacles
        if layer in z['layers'] and z['net'] != net and z['g'].area < 200: out.append(z['g'])
    out += [g for (L, n, g) in extra if L == layer and n != net]
    return out

def route(G, net, compA, compB, w, layers, extra, board_poly, win_margin=7.0, via_cost=2.0, align=None):
    pts = [it['g'] for it in compA + compB if it['kind'] != 'zone']
    bb = unary_union(pts).bounds
    win = (max(bb[0] - win_margin, G['bx0']), max(bb[1] - win_margin, G['by0']), min(bb[2] + win_margin, G['bx1']), min(bb[3] + win_margin, G['by1']))
    if align:   # phase the grid so a cell centre sits exactly on this point (lets a lane at V1's exact pitch exist)
        ax, ay = align
        win = (ax - math.ceil((ax - win[0]) / RES) * RES, ay - math.ceil((ay - win[1]) / RES) * RES, win[2], win[3])
    gr = Grid(G, win)
    global SLACK
    _sl = SLACK
    inside = gr.raster([board_poly.buffer(-(EDGE + w / 2))])
    blocked = {}; via_block = np.zeros((gr.H, gr.W), bool)
    for L in LAYERS:
        obs = obstacles(G, net, L, extra)
        if L in layers: blocked[L] = gr.raster([g.buffer(CLR + w / 2 + (RES if _sl is None else _sl), 6) for g in obs]) | ~inside
        via_block |= gr.raster([g.buffer(CLR + VIA_D / 2 + max(RES, 0.025), 6) for g in obs])
    via_block |= ~gr.raster([board_poly.buffer(-(EDGE + VIA_D / 2))])
    # start/goal masks: inside own-net pads and vias, and around own track endpoints
    def mask(comp):
        m = {L: np.zeros((gr.H, gr.W), bool) for L in layers}
        for it in comp:
            if it['kind'] in ('pad', 'via'):
                for L in layers:
                    if L in it['L']: m[L] |= gr.raster([it['g'].buffer(-min(0.05, w / 4))])
            elif it['kind'] == 'seg':
                s = it['o']
                if s['layer'] in layers:
                    m[s['layer']] |= gr.raster([Point(s['a']).buffer(s['w'] / 2), Point(s['b']).buffer(s['w'] / 2)])
        return m
    MA, MB = mask(compA), mask(compB)
    tgt = [(L, j, i) for L in layers for j, i in zip(*np.nonzero(MB[L]))]
    if not tgt: return None
    tj = np.array([t[1] for t in tgt]); ti = np.array([t[2] for t in tgt])
    tb = (ti.min(), tj.min(), ti.max(), tj.max())
    def h(i, j):
        dx = max(tb[0] - i, 0, i - tb[2]); dy = max(tb[1] - j, 0, j - tb[3])
        return math.hypot(dx, dy)
    import ctypes
    lib = ctypes.CDLL('/home/claude/fw/astar.so'); nl = len(layers); HW = gr.H * gr.W
    blk = np.stack([blocked[L] & ~(MA[L] | MB[L]) for L in layers]).astype(np.uint8)
    st = np.stack([MA[L] for L in layers]).astype(np.uint8); glm = np.stack([MB[L] for L in layers]).astype(np.uint8)
    vbu = np.ascontiguousarray(via_block, np.uint8); pn = {'B.Cu': 1.0, 'F.Cu': 1.6, 'In1.Cu': 1.2}; pn.update(globals().get('PN_OVR') or {})
    pen = (ctypes.c_double * nl)(*[pn[L] for L in layers]); tbc = (ctypes.c_int * 4)(*[int(v) for v in tb])
    from scipy.ndimage import distance_transform_edt
    hug = float(os.environ.get('HUG', '0')) if RES < 0.05 else 0.0   # >0: prefer running tight against existing copper
    mult = np.stack([1.0 + hug * np.minimum(distance_transform_edt(~b.astype(bool)) * RES, 0.8) / 0.8 for b in blk]).astype(np.float32) if hug else np.ones(blk.shape, np.float32)
    outn = 4 * (gr.H + gr.W) * 40; out = (ctypes.c_int * outn)()
    P8 = ctypes.POINTER(ctypes.c_uint8); lib.astar.restype = ctypes.c_int
    lib.astar.argtypes = [ctypes.c_int] * 3 + [P8] * 4 + [ctypes.POINTER(ctypes.c_double), ctypes.POINTER(ctypes.c_float), ctypes.c_double, ctypes.POINTER(ctypes.c_int), ctypes.POINTER(ctypes.c_int), ctypes.c_int]
    ln = lib.astar(nl, gr.W, gr.H, *[np.ascontiguousarray(x).ctypes.data_as(P8) for x in (blk, vbu, st, glm)], pen, mult.ctypes.data_as(ctypes.POINTER(ctypes.c_float)), via_cost / RES, tbc, out, outn)
    if ln < 0: return None
    path = [(out[q] // HW, (out[q] % HW) % gr.W, (out[q] % HW) // gr.W) for q in range(ln - 1, -1, -1)]
    # split into per-layer runs, then string-pull each run with raster line-of-sight
    runs = []; cur = [path[0]]
    for k in path[1:]:
        if k[0] != cur[-1][0]: runs.append(cur); cur = [k]
        else: cur.append(k)
    runs.append(cur)
    def los(L, a, b):
        n = int(max(abs(b[1] - a[1]), abs(b[2] - a[2]))) * 2 + 1
        for t in np.linspace(0, 1, n):
            i = int(round(a[1] + (b[1] - a[1]) * t)); j = int(round(a[2] + (b[2] - a[2]) * t))
            if blocked[L][j, i] and not (MA[L][j, i] or MB[L][j, i]): return False
        return True
    def octo(a, b):  # octilinear: horizontal, vertical or exact 45
        di, dj = b[1] - a[1], b[2] - a[2]
        return di == 0 or dj == 0 or abs(di) == abs(dj)
    def corners(a, b):  # the two straight+45 doglegs between grid nodes a and b
        di, dj = b[1] - a[1], b[2] - a[2]; m = min(abs(di), abs(dj))
        sx = int(di > 0) - int(di < 0); sy = int(dj > 0) - int(dj < 0)
        return [(a[0], a[1] + sx * m, a[2] + sy * m), (a[0], b[1] - sx * m, b[2] - sy * m)]
    segs, vias = [], []
    for r in runs:
        L = layers[r[0][0]]
        pts = [r[0]]; a = 0
        while a < len(r) - 1:
            b = len(r) - 1; via = None
            while b > a + 1:
                if octo(r[a], r[b]) and los(L, r[a], r[b]): break
                ok = [c for c in corners(r[a], r[b]) if los(L, r[a], c) and los(L, c, r[b])]
                if ok: via = ok[0]; break
                b -= 1
            if via is not None and via[1:] != r[a][1:] and via[1:] != r[b][1:]: pts.append(via)
            pts.append(r[b]); a = b
        # merge collinear consecutive pieces
        q = [pts[0]]
        for p in pts[1:]:
            if len(q) >= 2:
                d1 = (q[-1][1] - q[-2][1], q[-1][2] - q[-2][2]); d2 = (p[1] - q[-1][1], p[2] - q[-1][2])
                if d1[0] * d2[1] == d1[1] * d2[0] and d1[0] * d2[0] + d1[1] * d2[1] > 0: q[-1] = p; continue
            q.append(p)
        for p, t in zip(q, q[1:]):
            if p[1:] != t[1:]: segs.append((L, gr.xy(p[1], p[2]), gr.xy(t[1], t[2])))
    for r1, r2 in zip(runs, runs[1:]): vias.append(gr.xy(r2[0][1], r2[0][2]))
    # join the ends onto an exact anchor (track endpoint / via centre) with a tiny octilinear dogleg; pads need nothing
    def anchor(pt, comp, L):
        P = Point(pt); best = None
        for it in comp:
            if it['kind'] == 'seg' and it['o']['layer'] == L:
                for e in (it['o']['a'], it['o']['b']):
                    d = P.distance(Point(e))
                    if d <= it['o']['w'] / 2 + 2 * RES and (best is None or d < best[0]): best = (d, e)
            elif it['kind'] == 'pad' and L in it['L'] and it['g'].buffer(-0.02).contains(P):
                return None
            elif it['kind'] == 'via' and it['g'].contains(P):
                return it['o']['c']
        if best: return best[1]
        for it in comp:  # grid end grazes a pad/via without landing inside it: run in to the pad centre
            if it['kind'] in ('pad', 'via') and L in it['L'] and it['g'].distance(P) < 2 * RES: return it['o']['c']
        return None
    def dog(e, p):
        dx, dy = p[0] - e[0], p[1] - e[1]; m = min(abs(dx), abs(dy))
        c = (e[0] + math.copysign(m, dx), e[1] + math.copysign(m, dy))
        return [(u, v) for u, v in ((e, c), (c, p)) if math.hypot(v[0] - u[0], v[1] - u[1]) > 1e-4]
    if segs:
        L0 = segs[0][0]; e = anchor(segs[0][1], compA, L0)
        if e: segs = [(L0, u, v) for u, v in dog(e, segs[0][1])] + segs
        L1 = segs[-1][0]; e = anchor(segs[-1][2], compB, L1)
        if e: segs = segs + [(L1, v, u) for u, v in reversed(dog(e, segs[-1][2]))]
    return segs, vias

def kseg(L, a, b, w, netid):
    return (f'\t(segment\n\t\t(start {a[0]:.6f} {a[1]:.6f})\n\t\t(end {b[0]:.6f} {b[1]:.6f})\n\t\t(width {w})\n'
            f'\t\t(layer "{L}")\n\t\t(net {netid})\n\t\t(uuid "{uuid.uuid4()}")\n\t)\n')
def kvia(c, netid):
    return (f'\t(via\n\t\t(at {c[0]:.6f} {c[1]:.6f})\n\t\t(size {VIA_D})\n\t\t(drill {VIA_DR})\n\t\t(layers "F.Cu" "B.Cu")\n'
            f'\t\t(net {netid})\n\t\t(uuid "{uuid.uuid4()}")\n\t)\n')
