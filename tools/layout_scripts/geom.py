"""Copper geometry of a KiCad 9 board: pads, tracks, vias as shapely objects in absolute board coords."""
import re, math, json
from shapely.geometry import Point, LineString, box, Polygon
from shapely import affinity
from shapely.ops import unary_union
exec(open('/home/claude/fw/cmpmech.py').read().split("for path,label")[0])

def load_geom(path):
    t, x0, x1, y0, y1 = load(path)
    nets = {n[1]: n[2] for n in find(t, 'net')}
    pads = []   # dict(ref, num, net, layers, shape)
    for fp in find(t, 'footprint'):
        ref = ref_of(fp); at = find(fp, 'at')[0]; fx, fy = float(at[1]), float(at[2])
        frot = float(at[3]) if len(at) > 3 else 0.0
        flayer = find(fp, 'layer')[0][1]
        for p in find(fp, 'pad'):
            pa = find(p, 'at')[0]; px, py = float(pa[1]), float(pa[2]); prot = float(pa[3]) if len(pa) > 3 else frot
            sz = find(p, 'size')[0]; w, h = float(sz[1]), float(sz[2])
            ptype, pshape = p[2], p[3]
            if pshape in ('circle',): g = Point(0, 0).buffer(w / 2, 16)
            elif pshape in ('oval',):
                r = min(w, h) / 2; L = max(w, h) / 2 - r
                g = (LineString([(-L, 0), (L, 0)]) if w >= h else LineString([(0, -L), (0, L)])).buffer(r, 8)
            else: g = box(-w / 2, -h / 2, w / 2, h / 2)
            g = affinity.rotate(g, -prot, origin=(0, 0))   # KiCad rotates CCW on screen with y down -> negative in math coords
            # pad position is rotated by the footprint rotation
            a = math.radians(-frot)
            ax = fx + px * math.cos(a) - py * math.sin(a); ay = fy + px * math.sin(a) + py * math.cos(a)
            g = affinity.translate(g, ax, ay)
            lay = find(p, 'layers')[0][1:]
            L = set()
            for l in lay:
                if l == '*.Cu': L |= {'F.Cu', 'In1.Cu', 'In2.Cu', 'B.Cu'}
                elif l.endswith('.Cu'): L.add(l)
            net = find(p, 'net')[0][-1] if find(p, 'net') else ''
            pads.append(dict(ref=ref, num=p[1], net=net, layers=L, g=g, c=(ax, ay)))
    # copper graphics inside footprints (e.g. the antenna coil fp_lines) count as no-net copper
    for fp in find(t, 'footprint'):
        ref = ref_of(fp); at = find(fp, 'at')[0]; fx, fy = float(at[1]), float(at[2]); frot = float(at[3]) if len(at) > 3 else 0.0
        a = math.radians(-frot)
        for g in fp:
            if isinstance(g, list) and g[0] == 'fp_line' and find(g, 'layer') and find(g, 'layer')[0][1].endswith('.Cu'):
                st = find(g, 'start')[0]; en = find(g, 'end')[0]
                w = float(find(find(g, 'stroke')[0], 'width')[0][1]) if find(g, 'stroke') else float(find(g, 'width')[0][1])
                P = [(fx + float(q[1]) * math.cos(a) - float(q[2]) * math.sin(a), fy + float(q[1]) * math.sin(a) + float(q[2]) * math.cos(a)) for q in (st, en)]
                pads.append(dict(ref=ref, num='gfx', net='', layers={find(g, 'layer')[0][1]}, g=LineString(P).buffer(w / 2, 8), c=P[0]))
    segs = []
    for s in find(t, 'segment'):
        a = find(s, 'start')[0]; b = find(s, 'end')[0]; w = float(find(s, 'width')[0][1])
        segs.append(dict(net=nets[find(s, 'net')[0][1]], layer=find(s, 'layer')[0][1], w=w,
                         a=(float(a[1]), float(a[2])), b=(float(b[1]), float(b[2])),
                         g=LineString([(float(a[1]), float(a[2])), (float(b[1]), float(b[2]))]).buffer(w / 2, 8)))
    for s_ in find(t, 'arc'):
        a = find(s_, 'start')[0]; m = find(s_, 'mid')[0]; b = find(s_, 'end')[0]; w = float(find(s_, 'width')[0][1])
        pts = [(float(a[1]), float(a[2])), (float(m[1]), float(m[2])), (float(b[1]), float(b[2]))]
        segs.append(dict(net=nets[find(s_, 'net')[0][1]], layer=find(s_, 'layer')[0][1], w=w, a=pts[0], b=pts[2],
                         g=LineString(pts).buffer(w / 2, 8)))
    vias = []
    for v in find(t, 'via'):
        a = find(v, 'at')[0]; d = float(find(v, 'size')[0][1])
        vias.append(dict(net=nets[find(v, 'net')[0][1]], c=(float(a[1]), float(a[2])), d=d,
                         drill=float(find(v, 'drill')[0][1]), g=Point(float(a[1]), float(a[2])).buffer(d / 2, 16)))
    zones = []
    for z in find(t, 'zone'):
        pts = [(float(q[1]), float(q[2])) for q in find(find(z, 'polygon')[0], 'pts')[0] if isinstance(q, list) and q[0] == 'xy']
        lay = (find(z, 'layers') or find(z, 'layer'))[0][1:]
        zones.append(dict(net=find(z, 'net_name')[0][1], layers=lay, g=Polygon(pts),
                          prio=int(find(z, 'priority')[0][1]) if find(z, 'priority') else 0))
    return dict(t=t, x0=x0, y0=y0, nets=nets, pads=pads, segs=segs, vias=vias, zones=zones)
