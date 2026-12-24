import sys, re
sys.path.insert(0, '/home/claude/fw'); exec(open('/home/claude/fw/router.py').read())
path = sys.argv[1]; txt = open(path).read()
removed = 0; kept = []
def ends_dead(G, s):
    out = []
    for e in (s['a'], s['b']):
        P = Point(e).buffer(0.01); hit = False
        for p in G['pads']:
            if p['net'] == s['net'] and s['layer'] in p['layers'] and p['g'].intersects(P): hit = True; break
        if not hit:
            for v in G['vias']:
                if v['net'] == s['net'] and v['g'].intersects(P): hit = True; break
        if not hit:
            for z in G['zones']:
                if z['net'] == s['net'] and s['layer'] in z['layers'] and z['g'].intersects(P): hit = True; break
        if not hit:
            for t in G['segs']:
                if t is not s and t['net'] == s['net'] and t['layer'] == s['layer'] and t['g'].intersects(P): hit = True; break
        out.append(hit)
    return not all(out)
seg_re = re.compile(r'\n\t\(segment\n\t\t\(start ([\d.\-]+) ([\d.\-]+)\)\n\t\t\(end ([\d.\-]+) ([\d.\-]+)\).*?\n\t\)', re.S)
for it in range(40):
    G = load_geom(path); did = False
    for s in G['segs']:
        if not ends_dead(G, s): continue
        n0 = len(components(G, s['net']))
        G2 = dict(G); G2['segs'] = [t for t in G['segs'] if t is not s]
        if len(components(G2, s['net'])) > n0: kept.append((s['net'], s['layer'])); continue   # removing it would split the net
        for m in seg_re.finditer(txt):
            v = [float(m.group(k)) for k in range(1, 5)]
            if max(abs(v[0]-s['a'][0]), abs(v[1]-s['a'][1]), abs(v[2]-s['b'][0]), abs(v[3]-s['b'][1])) < 1e-4:
                txt = txt[:m.start()] + txt[m.end():]; removed += 1; did = True; break
        open(path, 'w').write(txt); break   # recompute geometry after every deletion
    if not did: break
print('pruned dead stubs:', removed, '| kept (load-bearing despite a loose end):', sorted(set(kept)))
