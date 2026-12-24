import sys, matplotlib
matplotlib.use('Agg')
import matplotlib.pyplot as plt
from matplotlib.patches import Polygon as MP
sys.path.insert(0, '/home/claude/fw'); exec(open('/home/claude/fw/geom.py').read())
path, out = sys.argv[1], sys.argv[2]
ylo, yhi = (float(sys.argv[3]), float(sys.argv[4])) if len(sys.argv) > 4 else (60, 131)
XL, XH = (float(sys.argv[5]), float(sys.argv[6])) if len(sys.argv) > 6 else (-0.5, 34.3)
G = load_geom(path); X0, Y0 = G['x0'], G['y0']
COL = {'B.Cu': '#2a7fff', 'F.Cu': '#e8452c', 'In1.Cu': '#c9a400', 'In2.Cu': '#2fa84f'}
NETC = {}
def draw(ax, layer):
    ax.set_title(layer, fontsize=9)
    for z in G['zones']:
        if layer in z['layers'] and z['net'] not in ('GND',) and z['g'].area < 400:
            xs, ys = z['g'].exterior.xy
            ax.fill([x - X0 for x in xs], [y - Y0 for y in ys], color='#bbbbbb', alpha=0.35, lw=0)
    for s in G['segs']:
        if s['layer'] != layer: continue
        g = s['g']; xs, ys = g.exterior.xy
        ax.fill([x - X0 for x in xs], [y - Y0 for y in ys], color=COL[layer], alpha=0.85, lw=0)
    for p in G['pads']:
        if layer not in p['layers']: continue
        xs, ys = p['g'].exterior.xy
        ax.fill([x - X0 for x in xs], [y - Y0 for y in ys], color='#333333' if p['net'] else '#999999', lw=0)
    for v in G['vias']:
        ax.add_patch(plt.Circle((v['c'][0] - X0, v['c'][1] - Y0), v['d'] / 2, color='#7b2cbf', lw=0))
    # footprint labels (bottom-side parts on B.Cu panel, top parts on F.Cu panel)
    seen = set()
    for p in G['pads']:
        if p['ref'] in seen: continue
        side = 'B.Cu' if 'B.Cu' in p['layers'] and 'F.Cu' not in p['layers'] else ('F.Cu' if 'F.Cu' in p['layers'] and 'B.Cu' not in p['layers'] else None)
        if side == layer:
            xs = [q['c'][0] for q in G['pads'] if q['ref'] == p['ref']]; ys = [q['c'][1] for q in G['pads'] if q['ref'] == p['ref']]
            ax.text(sum(xs) / len(xs) - X0, sum(ys) / len(ys) - Y0, p['ref'], fontsize=4.5, ha='center', va='center', color='#d00000')
            seen.add(p['ref'])
    for yb, lab in ((88.4, '1.2 band'), (106.4, ''), (115.4, 'H=0')):
        ax.axhline(yb, color='#00a000', lw=0.6, ls='--')
    ax.set_xlim(XL, XH); ax.set_ylim(yhi, ylo); ax.set_aspect('equal'); ax.tick_params(labelsize=6)
    ax.set_xticks(range(int(XL), int(XH)+1, 1)); ax.grid(lw=0.2)
fig, axs = plt.subplots(1, 2, figsize=(14, 7 * (yhi - ylo) / (XH - XL) + 1))
for ax, L in zip(axs, ('B.Cu', 'F.Cu')): draw(ax, L)
plt.tight_layout(); plt.savefig(out, dpi=170)
