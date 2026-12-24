import sys, itertools, collections
sys.path.insert(0,'/home/claude/fw'); exec(open('/home/claude/fw/geom.py').read())
from shapely.strtree import STRtree
def check(path, clr=0.127, verbose=True, focus=None):
    G=load_geom(path)
    items=[]   # (layer, net, geom, label)
    for p in G['pads']:
        for L in p['layers']: items.append((L,p['net'],p['g'],f"pad {p['ref']}.{p['num']}"))
    for s in G['segs']: items.append((s['layer'],s['net'],s['g'],f"trk {s['net']}"))
    for v in G['vias']:
        for L in ('F.Cu','In1.Cu','In2.Cu','B.Cu'): items.append((L,v['net'],v['g'],f"via {v['net']}"))
    # 1. dangling track ends: endpoint must touch same-net copper (pad, via, or another track)
    dang=[]
    for s in G['segs']:
        for e in (s['a'],s['b']):
            P=Point(e).buffer(0.01)
            ok=any(it[0]==s['layer'] and it[1]==s['net'] and it[2] is not s['g'] and it[2].intersects(P) for it in items)
            if not ok: dang.append((s['net'],s['layer'],tuple(round(v-o,2) for v,o in zip(e,(G['x0'],G['y0'])))))
    # 2. clearance between different nets on same layer
    viol=[]
    bylayer=collections.defaultdict(list)
    for it in items: bylayer[it[0]].append(it)
    for L,lst in bylayer.items():
        geoms=[it[2] for it in lst]; tree=STRtree(geoms)
        for i,it in enumerate(lst):
            for j in tree.query(it[2].buffer(clr)):
                if j<=i: continue
                jt=lst[j]
                if not it[1] or not jt[1] or it[1]==jt[1]: continue
                d=it[2].distance(jt[2])
                if d<clr-1e-4:
                    c=it[2].centroid
                    if focus is None or focus.intersects(it[2]) or focus.intersects(jt[2]):
                        viol.append((L,round(d,3),it[3],jt[3],round(c.x-G['x0'],2),round(c.y-G['y0'],2)))
    viol=sorted(set(viol))
    if verbose:
        print(f'{path}: dangling track ends {len(dang)}; clearance violations (<{clr} mm) {len(viol)}')
        for d in dang[:20]: print('   dangling',d)
        for v in viol[:30]: print('   clr',v)
    return G,dang,viol
if __name__=='__main__':
    check(sys.argv[1], float(sys.argv[2]) if len(sys.argv)>2 else 0.127)
