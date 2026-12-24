import sys, re
sys.path.insert(0, '/home/claude/fw'); exec(open('/home/claude/fw/router.py').read())
SRC, DST = sys.argv[1], sys.argv[2]
import os
MAP = dict(kv.split('=') for kv in os.environ['MAP'].split(',')) if os.environ.get('MAP') else {'/SPI1_SCK': '39', '/SPI1_MISO': '40', '/SPI1_MOSI': '41', '/SPI1_NSS': '42', '/NFC_RST': '43', '/NFC_IRQ': '38', '/~{SLEEP}': '45'}
txt = open(SRC).read(); G = load_geom(SRC)
netid = {name: nid for nid, name in re.findall(r'\(net (\d+) "([^"]*)"\)', txt[:txt.find('(footprint')])}
# 1. drop each net's copper hanging off its old U2 pad (it points at the wrong edge now)
seg_re = re.compile(r'\n\t\(segment\n\t\t\(start ([\d.\-]+) ([\d.\-]+)\)\n\t\t\(end ([\d.\-]+) ([\d.\-]+)\).*?\n\t\)', re.S)
via_re = re.compile(r'\n\t\(via\n\t\t\(at ([\d.\-]+) ([\d.\-]+)\).*?\n\t\)', re.S)
gone = 0
for net in MAP:
    for comp in components(G, net):
        if not any(it['kind'] == 'pad' and it['o']['ref'] == 'U2' for it in comp): continue
        for it in comp:
            if it['kind'] == 'seg':
                s = it['o']
                for m in seg_re.finditer(txt):
                    v = [float(m.group(k)) for k in range(1, 5)]
                    if max(abs(v[0]-s['a'][0]), abs(v[1]-s['a'][1]), abs(v[2]-s['b'][0]), abs(v[3]-s['b'][1])) < 1e-4: txt = txt[:m.start()] + txt[m.end():]; gone += 1; break
            elif it['kind'] == 'via':
                for m in via_re.finditer(txt):
                    if abs(float(m.group(1)) - it['o']['c'][0]) < 1e-4 and abs(float(m.group(2)) - it['o']['c'][1]) < 1e-4: txt = txt[:m.start()] + txt[m.end():]; gone += 1; break
# 2. re-net U2's pads: old pins become no-connects, new pins take the signals
i = txt.find('(property "Reference" "U2"'); fs = txt.rfind('\n\t(footprint', 0, i); fe = txt.find('\n\t(footprint', i); fp = txt[fs:fe]
pads = {m.group(1): m for m in re.finditer(r'\(pad "(\d+)".*?\(net (\d+) "([^"]*)"\)', fp, re.S)}
old = {net: num for num, m in pads.items() for net in MAP if m.group(3) == net}
newnet = {}
for net, num in MAP.items(): newnet[num] = net
for net, num in old.items():
    if num not in newnet: newnet[num] = None   # freed pin: no net
def setnet(fp, num, net):
    m = re.search(r'(\(pad "' + num + r'".*?)\s*\(net \d+ "[^"]*"\)', fp, re.S)
    return fp[:m.end(1)] + ('' if net is None else f' (net {netid[net]} "{net}")') + fp[m.end():]
for num, net in newnet.items(): fp = setnet(fp, num, net)
txt = txt[:fs] + fp + txt[fe:]
open(DST, 'w').write(txt)
print('removed old U2-side copper items:', gone); print('pin changes:', {net: f'{old[net]}->{MAP[net]}' for net in MAP})
