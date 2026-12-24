import json, uuid, math, sys

B = json.load(open('/home/claude/sch/board.json'))
FPC='Capacitor_SMD:C_0402_1005Metric'; FPR='Resistor_SMD:R_0402_1005Metric'; FPT='TestPoint:TestPoint_Pad_D1.5mm'
for r,v,fp in [('C33','1uF',FPC),('C34','10nF',FPC),('C35','CE match',FPC),('C36','CE match',FPC),('R5','0R',FPR),('R6','0R',FPR),
               ('TP5','TAD1',FPT),('R7','0R',FPR),('R8','0R',FPR),('TP6','TAD2',FPT),('TP7','MOSI',FPT),('TP8','MISO',FPT),('TP9','SCLK',FPT),('TP10','IRQ',FPT)]:
    B[r]={'value':v,'fp':fp,'path':None,'datasheet':'','desc':'','pads':{}}
for r,v,fp in [('C37','5.6pF',FPC),('C38','5.6pF',FPC),('R9','RQ',FPR)]:
    B[r]={'value':v,'fp':fp,'path':None,'datasheet':'','desc':'','pads':{}}
for r,v in {'C3':'220pF','C4':'220pF','C5':'43pF','C6':'43pF','C7':'100pF','C8':'100pF','R2':'2.8R','R3':'2.8R','C10':'220pF','C11':'220pF'}.items(): B[r]['value']=v
for r in ('R2','R3'): B[r]['fp']='Resistor_SMD:R_0603_1608Metric'
DNP={'C35','C36','R7','R8','C37','C38','R9'}
ROOT = '6e1f6a8e-1c2b-4c55-9a1d-4f0b7c3a9e21'
PROJ = 'NFCInputModule'
FS = '(effects (font (size 1.27 1.27)))'
def U(): return str(uuid.uuid4())
def f(v): return ('%.4f' % v).rstrip('0').rstrip('.')

# ---------------- library symbols (lib coords, y up) ----------------
LIB = {}
def pin(num, name, etype, x, y, ang, length, hide=False):
    return dict(num=num, name=name, type=etype, x=x, y=y, ang=ang, len=length, hide=hide)

def libsym(name, pins, gfx, ref, value, pin_names=True, pin_numbers=True, power=False, name_offset=0.508):
    LIB[name] = dict(pins=pins, gfx=gfx, ref=ref, value=value, pin_names=pin_names,
                     pin_numbers=pin_numbers, power=power, name_offset=name_offset)

def two_pin(name, gfx, ref, t1='passive', t2='passive'):
    libsym(name, [pin('1', '~', t1, 0, 3.81, 270, 1.27), pin('2', '~', t2, 0, -3.81, 90, 1.27)],
           gfx, ref, name.split(':')[1], pin_names=False, pin_numbers=False)

S = '(stroke (width 0.254) (type default))'
S0 = '(stroke (width 0) (type default))'
NF = '(fill (type none))'
def rect(x1, y1, x2, y2, fill='none', w=0.254):
    return f'(rectangle (start {f(x1)} {f(y1)}) (end {f(x2)} {f(y2)}) (stroke (width {w}) (type default)) (fill (type {fill})))'
def poly(pts, w=0.254, fill='none'):
    return '(polyline (pts ' + ' '.join(f'(xy {f(x)} {f(y)})' for x, y in pts) + f') (stroke (width {w}) (type default)) (fill (type {fill})))'
def arc(s, m, e, w=0.254):
    return f'(arc (start {f(s[0])} {f(s[1])}) (mid {f(m[0])} {f(m[1])}) (end {f(e[0])} {f(e[1])}) (stroke (width {w}) (type default)) {NF})'
def circ(x, y, r, w=0.254, fill='none'):
    return f'(circle (center {f(x)} {f(y)}) (radius {f(r)}) (stroke (width {w}) (type default)) (fill (type {fill})))'

two_pin('NFC:R', [rect(-1.016, -2.54, 1.016, 2.54)], 'R')
two_pin('NFC:C', [poly([(-2.032, 0.762), (2.032, 0.762)], 0.508), poly([(-2.032, -0.762), (2.032, -0.762)], 0.508),
                  poly([(0, 2.54), (0, 0.762)], 0), poly([(0, -0.762), (0, -2.54)], 0)], 'C')
two_pin('NFC:L', [arc((0, 2.54), (0.635, 1.905), (0, 1.27)), arc((0, 1.27), (0.635, 0.635), (0, 0)),
                  arc((0, 0), (0.635, -0.635), (0, -1.27)), arc((0, -1.27), (0.635, -1.905), (0, -2.54))], 'L')
two_pin('NFC:FerriteBead', [poly([(-0.635, 2.032), (1.651, 0.762), (0.635, -2.032), (-1.651, -0.762), (-0.635, 2.032)]),
                            poly([(0, 2.54), (0, 1.4)], 0), poly([(0, -1.4), (0, -2.54)], 0)], 'FB')
two_pin('NFC:D_TVS', [poly([(-1.27, 1.27), (1.27, 1.27), (0, 0), (-1.27, 1.27)]),
                      poly([(-1.27, -1.27), (1.27, -1.27), (0, 0), (-1.27, -1.27)]),
                      poly([(-1.778, 0.508), (-1.27, 0), (1.27, 0), (1.778, -0.508)]),
                      poly([(0, 2.54), (0, 1.27)], 0), poly([(0, -1.27), (0, -2.54)], 0)], 'D')
two_pin('NFC:SolderJumper_2_Open', [rect(-1.016, 0.381, 1.016, 1.524, 'outline'), rect(-1.016, -0.381, 1.016, -1.524, 'outline'),
                                    poly([(0, 2.54), (0, 1.524)], 0), poly([(0, -1.524), (0, -2.54)], 0)], 'JP')
libsym('NFC:TestPoint', [pin('1', '1', 'passive', 0, 0, 90, 0)],
       [circ(0, 3.048, 0.762), poly([(0, 0), (0, 2.286)], 0)], 'TP', 'TestPoint', pin_names=False, pin_numbers=False)
libsym('NFC:MountingHole_Pad', [pin('1', '1', 'input', 0, -2.54, 90, 2.54)],
       [circ(0, 1.27, 1.27, 1.27)], 'H', 'MountingHole_Pad', pin_names=False, pin_numbers=False)
libsym('NFC:MountingHole', [], [circ(0, 0, 1.27, 1.27)], 'H', 'MountingHole', pin_names=False, pin_numbers=False)
libsym('NFC:Antenna_Loop', [pin('1', '1', 'passive', -2.54, 20.32, 0, 2.54), pin('2', '2', 'passive', -2.54, -20.32, 0, 2.54)],
       [poly([(0, 20.32), (7.62, 20.32), (7.62, -20.32), (0, -20.32)]),
        poly([(0, 17.78), (5.08, 17.78), (5.08, -17.78), (1.27, -17.78)], 0.152),
        poly([(0, 20.32), (0, 17.78)], 0.152), poly([(1.27, -17.78), (0, -20.32)], 0.152)],
       'AE', 'Antenna_Loop', pin_names=False, pin_numbers=True)
libsym('NFC:Crystal_GND24', [pin('1', '1', 'passive', -3.81, 0, 0, 1.778), pin('3', '3', 'passive', 3.81, 0, 180, 1.778),
                             pin('2', '2', 'passive', 0, -5.08, 90, 3.048), pin('4', '4', 'passive', 0, -5.08, 90, 3.048, hide=True)],
       [rect(-1.143, -2.032, 1.143, 2.032), poly([(-2.032, -1.27), (-2.032, 1.27)], 0.3), poly([(2.032, -1.27), (2.032, 1.27)], 0.3)],
       'Y', 'Crystal', pin_names=False, pin_numbers=True)
libsym('NFC:Conn_02x04_Odd_Even',
       [pin(str(2 * i + 1), 'Pin_%d' % (2 * i + 1), 'passive', -5.08, 7.62 - 5.08 * i, 0, 3.81) for i in range(4)] +
       [pin(str(2 * i + 2), 'Pin_%d' % (2 * i + 2), 'passive', 7.62, 7.62 - 5.08 * i, 180, 3.81) for i in range(4)],
       [rect(-1.27, 10.16, 3.81, -10.16, 'background')], 'J', 'Conn_02x04_Odd_Even', pin_names=False, pin_numbers=True)

def ic(name, ref, value, left, right, top, bottom, half_w, rows_top):
    """left/right: lists of (num,name,type) or None (gap) top->down; top/bottom: list of (x, [(num,name,type),...])"""
    pins = []
    for side, lst, x, ang in (('L', left, -half_w - 2.54, 0), ('R', right, half_w + 2.54, 180)):
        for i, p in enumerate(lst):
            if p is None: continue
            pins.append(pin(p[0], p[1], p[2], x, rows_top - 2.54 * i, ang, 2.54, hide=len(p) > 3 and p[3]))
    nrows = max(len(left), len(right))
    ytop = rows_top + 8.89
    ybot = rows_top - 2.54 * (nrows - 1) - 8.89
    for x, stack in top:
        for k, p in enumerate(stack):
            pins.append(pin(p[0], p[1], p[2], x, ytop + 2.54, 270, 2.54, hide=k > 0))
    for x, stack in bottom:
        for k, p in enumerate(stack):
            pins.append(pin(p[0], p[1], p[2], x, ybot - 2.54, 90, 2.54, hide=k > 0))
    libsym(name, pins, [rect(-half_w, ytop, half_w, ybot, 'background')], ref, value, name_offset=1.016)
    return ytop, ybot

# ST25R300 (pin functions as recorded on the PCB pads)
ic('NFC:ST25R300', 'U', 'ST25R300',
   left=[('1', 'IRQ', 'output'), ('2', 'MISO', 'tri_state'), ('31', 'MOSI', 'input'), ('32', 'SCLK', 'input'),
         ('30', 'BSS', 'input'), ('29', 'RESET', 'input'), None, ('6', 'GPIO1', 'bidirectional'), None, ('9', 'GPIO2', 'bidirectional'),
         None, ('11', 'TAD1', 'passive'), None, ('12', 'TAD2', 'passive')],
   right=[('14', 'RFO1', 'passive'), ('16', 'RFO2', 'passive'), None, ('21', 'RFI1', 'passive'), ('22', 'RFI2', 'passive'),
          None, ('26', 'XTI', 'passive'), ('27', 'XTO', 'passive'), None, None, ('23', 'AGD', 'passive')],
   top=[(-12.7, [('13', 'VDD', 'power_in')]), (-7.62, [('19', 'VDD_TX', 'passive')]), (-2.54, [('18', 'VDD_DR', 'passive')]),
        (2.54, [('20', 'VDD_A', 'passive')]), (7.62, [('5', 'VDD_D', 'passive')]), (12.7, [('3', 'VDD_IO', 'power_in')])],
   bottom=[(0, [('33', 'VSS', 'power_in'), ('4', 'GND_D', 'power_in'), ('7', 'GND_GPIO', 'power_in'), ('8', 'N.C.', 'power_in'),
                ('10', 'N.C.', 'power_in'), ('15', 'GND_DR', 'power_in'), ('17', 'N.C.', 'power_in'),
                ('24', 'N.C.', 'power_in'), ('25', 'GND_A', 'power_in'), ('28', 'VSS', 'power_in')])],
   half_w=15.24, rows_top=12.7)

UNUSED_L = [('2', 'PC13'), ('3', 'PC14'), ('4', 'PC15'), ('5', 'PH0'), ('6', 'PH1'),
            ('14', 'PA4'), ('15', 'PA5'), ('20', 'PB2')]
UNUSED_R = [('21', 'PB10'), ('25', 'PB12'), ('26', 'PB13'), ('27', 'PB14'), ('28', 'PB15'),
            ('11', 'PA1'), ('13', 'PA3'), ('16', 'PA6'), ('17', 'PA7'), ('18', 'PB0'), ('19', 'PB1'), ('45', 'PB8'), ('46', 'PB9')]
ic('NFC:STM32U575CIUx', 'U', 'STM32U575CIUx',
   left=[('7', 'NRST', 'input'), ('44', 'PH3-BOOT0', 'bidirectional'), None, ('34', 'PA13', 'bidirectional'), None,
         ('37', 'PA14', 'bidirectional'), None, ('32', 'USB_OTG_FS_DM', 'bidirectional'), ('33', 'USB_OTG_FS_DP', 'bidirectional'),
         None, ('31', 'PA10', 'bidirectional'), None, ('10', 'PA0', 'bidirectional'), None,
         ('12', 'PA2', 'bidirectional'), None, ('22', 'VCAP', 'passive'), None] +
        [(n, m, 'bidirectional') for n, m in UNUSED_L],
   right=[('39', 'PB3/SPI1_SCK', 'bidirectional'), ('40', 'PB4/SPI1_MISO', 'bidirectional'), ('41', 'PB5/SPI1_MOSI', 'bidirectional'),
          ('42', 'PB6', 'bidirectional'), None, ('38', 'PA15', 'bidirectional'), ('43', 'PB7', 'bidirectional'), None,
          ('29', 'PA8', 'bidirectional'), None, ('30', 'PA9', 'bidirectional'), None] +
         [(n, m, 'bidirectional') for n, m in UNUSED_R],
   top=[(-7.62, [('1', 'VBAT', 'power_in')]), (0, [('24', 'VDD', 'power_in'), ('36', 'VDD', 'power_in'), ('48', 'VDD', 'power_in')]),
        (7.62, [('9', 'VDDA', 'power_in')])],
   bottom=[(-5.08, [('49', 'VSS', 'power_in'), ('23', 'VSS', 'power_in'), ('35', 'VSS', 'power_in'), ('47', 'VSS', 'power_in')]),
           (5.08, [('8', 'VSSA', 'power_in')])],
   half_w=15.24, rows_top=27.94)

# power symbols
POWER_GFX = {
    'power:GND': [poly([(0, 0), (0, -1.27), (1.27, -1.27), (0, -2.54), (-1.27, -1.27), (0, -1.27)], 0)],
    'power:+3V3': [poly([(-0.762, 1.27), (0, 2.54)], 0), poly([(0, 0), (0, 2.54)], 0), poly([(0, 2.54), (0.762, 1.27)], 0)],
    'power:+5V': [poly([(-0.762, 1.27), (0, 2.54)], 0), poly([(0, 0), (0, 2.54)], 0), poly([(0, 2.54), (0.762, 1.27)], 0)],
    'power:PWR_FLAG': [poly([(0, 0), (0, 1.27), (-1.016, 1.905), (0, 2.54), (1.016, 1.905), (0, 1.27)], 0)],
}
for nm, g in POWER_GFX.items():
    v = nm.split(':')[1]
    ang = 270 if v == 'GND' else 90
    libsym(nm, [pin('1', 'pwr' if v == 'PWR_FLAG' else v, 'power_out' if v == 'PWR_FLAG' else 'power_in', 0, 0, ang, 0, hide=True)],
           g, '#FLG' if v == 'PWR_FLAG' else '#PWR', v, power=True, pin_numbers=False)

def lib_text():
    out = []
    for name, d in LIB.items():
        short = name.split(':')[1]
        hdr = f'(symbol "{name}"'
        if d['power']: hdr += ' (power)'
        if not d['pin_numbers']: hdr += ' (pin_numbers hide)'
        hdr += f' (pin_names (offset {f(d["name_offset"])})' + ('' if d['pin_names'] else ' hide') + ')'
        hdr += ' (in_bom yes) (on_board yes)'
        out.append(hdr)
        out.append(f'  (property "Reference" "{d["ref"]}" (at 0 0 0) (effects (font (size 1.27 1.27)){" hide" if d["power"] else ""}))')
        out.append(f'  (property "Value" "{d["value"]}" (at 0 0 0) {FS})')
        out.append(f'  (property "Footprint" "" (at 0 0 0) (effects (font (size 1.27 1.27)) hide))')
        out.append(f'  (property "Datasheet" "" (at 0 0 0) (effects (font (size 1.27 1.27)) hide))')
        out.append(f'  (symbol "{short}_0_1" ' + ' '.join(d['gfx']) + ')')
        ps = []
        for p in d['pins']:
            ps.append(f'(pin {p["type"]} line (at {f(p["x"])} {f(p["y"])} {p["ang"]}) (length {f(p["len"])})' +
                      (' hide' if p['hide'] else '') +
                      f' (name "{p["name"]}" {FS}) (number "{p["num"]}" {FS}))')
        out.append(f'  (symbol "{short}_1_1" ' + ' '.join(ps) + ')')
        out.append(')')
    return '\n'.join(out)

# ---------------- schematic items (sheet coords, y down) ----------------
items = []
placed = {}   # ref -> (libname, x, y, rot)
pwr_n = [0]

def rot_pt(px, py, rot):
    a = math.radians(rot)
    rx = px * math.cos(a) - py * math.sin(a)
    ry = px * math.sin(a) + py * math.cos(a)
    return rx, ry

def pin_xy(ref, num):
    lib, x, y, rot = placed[ref]
    for p in LIB[lib]['pins']:
        if p['num'] == num:
            rx, ry = rot_pt(p['x'], p['y'], rot)
            return (round(x + rx, 4), round(y - ry, 4))
    raise KeyError((ref, num))

def prop(name, val, x, y, hide=False, ang=0, justify=None, size=1.27, pid=0):
    j = f' (justify {justify})' if justify else ''
    return (f'(property "{name}" "{val}" (at {f(x)} {f(y)} {ang}) (id {pid}) '
            f'(effects (font (size {size} {size})){j}{" hide" if hide else ""}))')

def place(ref, lib, x, y, rot=0, value=None, refpos=None, valpos=None, uid=None, power=False, val_hide=False):
    d = LIB[lib]
    placed[ref] = (lib, x, y, rot)
    info = B.get(ref, {})
    val = value if value is not None else info.get('value', d['value'])
    uid = uid or info.get('path') or U()
    if refpos is None:
        if rot in (0, 180): refpos, valpos = (x + 2.54, y - 1.27, 'left'), (x + 2.54, y + 1.27, 'left')
        else: refpos, valpos = (x, y - 3.175, None), (x, y + 3.175, None)
    fang = 90 if rot in (90, 270) else 0
    def fix(pos, txt):
        px, py, j = pos
        if rot != 0 and j:
            w = len(txt) * 1.05
            px = px + w / 2 if j == 'left' else px - w / 2
            j = None
        return px, py, j
    refpos = fix(refpos, ref); valpos = fix(valpos, val)
    s = [f'(symbol (lib_id "{lib}") (at {f(x)} {f(y)} {rot}) (unit 1)',
         f'  (in_bom {"no" if power else "yes"}) (on_board {"no" if power else "yes"}) (dnp {"yes" if ref in DNP else "no"})', f'  (uuid {uid})',
         '  ' + prop('Reference', ref, refpos[0], refpos[1], hide=power, justify=refpos[2], pid=0, ang=fang),
         '  ' + prop('Value', val, valpos[0], valpos[1], justify=valpos[2], pid=1, ang=fang, hide=val_hide),
         '  ' + prop('Footprint', info.get('fp', ''), x, y, hide=True, pid=2),
         '  ' + prop('Datasheet', info.get('datasheet', '') or '~', x, y, hide=True, pid=3)]
    if info.get('desc'): s.append('  ' + prop('Description', info['desc'].replace('"', "'"), x, y, hide=True, pid=4))
    for p in d['pins']:
        s.append(f'  (pin "{p["num"]}" (uuid {U()}))')
    s.append(f'  (instances (project "{PROJ}" (path "/{ROOT}" (reference "{ref}") (unit 1))))')
    s.append(')')
    items.append('\n'.join(s))

def power(kind, x, y, rot=0):
    pwr_n[0] += 1
    ref = ('#FLG%02d' if kind == 'PWR_FLAG' else '#PWR%03d') % pwr_n[0]
    if rot == 0:
        vp = (x, y + 3.81, None) if kind == 'GND' else (x, y - 3.81, None)
    elif rot == 180:
        vp = (x, y - 3.81, None) if kind == 'GND' else (x, y + 3.81, None)
    elif rot == 270:
        vp = (x + 3.81, y, 'left')
    else:
        vp = (x - 3.81, y, 'right')
    place(ref, 'power:' + kind, x, y, rot, value=kind if kind != 'PWR_FLAG' else 'PWR_FLAG', refpos=(x, y, None), valpos=vp, power=True)

def wire(a, b):
    items.append(f'(wire (pts (xy {f(a[0])} {f(a[1])}) (xy {f(b[0])} {f(b[1])})) (stroke (width 0) (type default)) (uuid {U()}))')

def wires(*pts):
    for a, b in zip(pts, pts[1:]): wire(a, b)

def junction(p):
    items.append(f'(junction (at {f(p[0])} {f(p[1])}) (diameter 0) (color 0 0 0 0) (uuid {U()}))')

def label(name, p, ang=0):
    j = {0: 'left bottom', 180: 'right bottom', 90: 'left bottom', 270: 'right bottom'}[ang]
    items.append(f'(label "{name}" (at {f(p[0])} {f(p[1])} {ang}) (fields_autoplaced) (effects (font (size 1.27 1.27)) (justify {j})) (uuid {U()}))')

def nc(p):
    items.append(f'(no_connect (at {f(p[0])} {f(p[1])}) (uuid {U()}))')

def text(t, x, y, size=1.27, bold=False, ang=0):
    t = t.replace('"', "'").replace('\n', '\\n')
    items.append(f'(text "{t}" (at {f(x)} {f(y)} {ang}) (effects (font (size {size} {size}){" bold" if bold else ""}) (justify left bottom)) (uuid {U()}))')

def frame(x1, y1, x2, y2, title):
    items.append(f'(rectangle (start {f(x1)} {f(y1)}) (end {f(x2)} {f(y2)}) (stroke (width 0.254) (type dash) (color 120 120 120 1)) (fill (type none)) (uuid {U()}))')
    text(title, x1 + 2.54, y1 + 5.08, size=2.54, bold=True)

def pwr_at(ref, num, kind, rot=None, stub=None):
    """Attach a power symbol to a pin. stub=(dx,dy) wire first."""
    p = pin_xy(ref, num)
    if stub:
        q = (p[0] + stub[0], p[1] + stub[1]); wire(p, q); p = q
    if rot is None: rot = 0
    power(kind, p[0], p[1], rot)

def lab_at(ref, num, name, ang, stub=None):
    p = pin_xy(ref, num)
    if stub:
        q = (p[0] + stub[0], p[1] + stub[1]); wire(p, q); p = q
    label(name, p, ang)

def vpart(ref, lib, x, y, top, bot, rot=0):
    """Vertical 2-pin part. top/bot: ('pwr',kind) | ('lab',name) | None. rot 0 => pin1 top, 180 => pin2 top."""
    place(ref, lib, x, y, rot)
    tpin, bpin = ('1', '2') if rot == 0 else ('2', '1')
    for pn, spec, side in ((tpin, top, 'top'), (bpin, bot, 'bot')):
        if spec is None: continue
        kind, v = spec
        if kind == 'pwr':
            pwr_at(ref, pn, v, rot=(0 if v != 'GND' else 0) if side == 'top' and v != 'GND' else (180 if (side == 'top' and v == 'GND') else (0 if v == 'GND' else 180)))
        else:
            lab_at(ref, pn, v, 90 if side == 'top' else 270)

G = 2.54
# ============ Block A: Framework host interface ============
frame(12.7, 25.4, 101.6, 116.84, 'Framework 16 input-module interface')
place('J1', 'NFC:Conn_02x04_Odd_Even', 50.8, 58.42, 0, value='Pogo 2x4',
      refpos=(52.07, 46.99, None), valpos=(52.07, 71.12, None))
pwr_at('J1', '1', 'GND', stub=(-10.16, 0))
lab_at('J1', '3', 'USB_DN', 180)
lab_at('J1', '5', 'USB_DP', 180)
pwr_at('J1', '7', 'GND', stub=(-10.16, 0))
pwr_at('J1', '2', '+5V', stub=(12.7, 0))
lab_at('J1', '4', 'BOARD_ID', 0)
lab_at('J1', '6', '~{SLEEP}', 0)
pwr_at('J1', '8', '+3V3', stub=(12.7, 0))
for i, k in enumerate(['+5V', '+3V3', 'GND']):
    x = 68.58 + 12.7 * i; y = 38.1
    if k == 'GND':
        power('GND', x, y + 2.54, 0); wire((x, y), (x, y + 2.54)); power('PWR_FLAG', x, y, 0)
    else:
        power(k, x, y, 0); wire((x, y), (x, y + 2.54)); power('PWR_FLAG', x, y + 2.54, 180)
text('Host rails enter here; no on-board regulator.', 17.78, 40.64)
# TVS / bulk / board ID row
row_y = 86.36
specs = [('D2', 'NFC:D_TVS', ('pwr', '+5V')), ('D1', 'NFC:D_TVS', ('pwr', '+3V3')), ('D3', 'NFC:D_TVS', ('lab', 'USB_DP')),
         ('D4', 'NFC:D_TVS', ('lab', 'USB_DN')), ('D5', 'NFC:D_TVS', ('lab', '~{SLEEP}'))]
for i, (r, l, top) in enumerate(specs):
    vpart(r, l, 20.32 + 10.16 * i, row_y, top, ('pwr', 'GND'), rot=180)
vpart('C1', 'NFC:C', 71.12, row_y, ('pwr', '+5V'), ('pwr', 'GND'))
vpart('C2', 'NFC:C', 81.28, row_y, ('pwr', '+3V3'), ('pwr', 'GND'))
vpart('R1', 'NFC:R', 93.98, row_y, ('lab', 'BOARD_ID'), ('pwr', 'GND'))
text('ESD on every pogo signal', 17.78, 99.06)
text('180k = small module ID', 68.58, 99.06)
# mounting
for i, (r, lib) in enumerate([('H1', 'NFC:MountingHole_Pad'), ('H2', 'NFC:MountingHole_Pad'), ('H3', 'NFC:MountingHole'), ('H4', 'NFC:MountingHole')]):
    x = 20.32 + 20.32 * i
    place(r, lib, x, 109.22, 0, refpos=(x + 2.54, 107.95, 'left'), valpos=(x + 2.54, 110.49, 'left'))
    if lib.endswith('Pad'): nc(pin_xy(r, '1'))

# ============ Block B: MCU ============
frame(104.14, 25.4, 218.44, 177.8, 'MCU: STM32U575 (USB device + NFC host)')
place('U2', 'NFC:STM32U575CIUx', 157.48, 114.3, 0, refpos=(177.8, 165.1, 'left'), valpos=(177.8, 167.64, 'left'))
lab_at('U2', '7', 'NRST', 180)
lab_at('U2', '44', 'BOOT0', 180)
for num, tp in (('34', 'TP1'), ('37', 'TP2')):
    p = pin_xy('U2', num); q = (p[0] - 5.08, p[1]); wire(p, q)
    place(tp, 'NFC:TestPoint', q[0], q[1], 90, refpos=(q[0] - 3.05, q[1] - 2.54, None), valpos=(q[0] - 10.16, q[1], None))
lab_at('U2', '32', 'USB_DN', 180)
lab_at('U2', '33', 'USB_DP', 180)
lab_at('U2', '31', '~{SLEEP}', 180)
p = pin_xy('U2', '22'); q = (p[0] - 5.08, p[1]); wire(p, q)
place('C24', 'NFC:C', q[0], q[1] + 3.81, 0, refpos=(q[0] - 2.54, q[1] + 2.54, 'right'), valpos=(q[0] - 2.54, q[1] + 5.08, 'right'))
pwr_at('C24', '2', 'GND')
for n, _ in UNUSED_L + UNUSED_R: nc(pin_xy('U2', n))
for num, nm in (('39', 'SPI1_SCK'), ('40', 'SPI1_MISO'), ('41', 'SPI1_MOSI'), ('42', 'SPI1_NSS'), ('38', 'NFC_IRQ'), ('43', 'NFC_RST')):
    lab_at('U2', num, nm, 0)
for num, r, nm in (('29', 'R5', 'NFC_GPIO1'), ('30', 'R6', 'NFC_GPIO2')):
    p = pin_xy('U2', num)
    place(r, 'NFC:R', p[0] + 5.08, p[1], 90, refpos=(p[0] + 2.79, p[1] - 2.54, None), valpos=(p[0] + 7.62, p[1] - 2.54, None))
    a_, b_ = sorted([pin_xy(r, '1'), pin_xy(r, '2')]); wire(p, a_); label(nm, b_, 0)
text('PA8/PA9 = TIM1_CH1/CH2 capture', 178.8, 147.32)
for num, r, nm in (('10', 'R7', 'NFC_TAD1'), ('12', 'R8', 'NFC_TAD2')):
    p = pin_xy('U2', num)
    place(r, 'NFC:R', p[0] - 5.08, p[1], 90, refpos=(p[0] - 7.37, p[1] - 2.54, None), valpos=(p[0] - 2.54, p[1] - 2.54, None))
    a_, b_ = sorted([pin_xy(r, '1'), pin_xy(r, '2')]); wire(b_, p); label(nm, a_, 180)
text('R7/R8 DNP: PA0/PA2 = TIM2_CH1/CH3', 106.68, 170.18)
for num in ('1', '24', '9'): pwr_at('U2', num, '+3V3')
for num in ('49', '8'): pwr_at('U2', num, 'GND')
# 3V3 decoupling row
for i, r in enumerate(['C28', 'C29', 'C25', 'C26', 'C27']):
    vpart(r, 'NFC:C', 129.54 + 10.16 * i, 50.8, ('pwr', '+3V3'), ('pwr', 'GND'))
text('VDD/VDDA/VBAT decoupling: 1uF + 4x100nF', 124.46, 38.1)
# ============ Block E: debug, boot and reset ============
frame(12.7, 121.92, 101.6, 210.82, 'Debug, boot and reset')
N = (25.4, 142.24)
label('NRST', N, 180)
place('C30', 'NFC:C', N[0], N[1] + 3.81, 0); pwr_at('C30', '2', 'GND')
wire(N, (35.56, N[1]))
place('JP1', 'NFC:SolderJumper_2_Open', 35.56, N[1] + 3.81, 180); pwr_at('JP1', '1', 'GND')
B0 = (53.34, 142.24)
label('BOOT0', B0, 180)
place('R4', 'NFC:R', B0[0], B0[1] + 3.81, 0); pwr_at('R4', '2', 'GND')
wire(B0, (60.96, B0[1]))
place('JP2', 'NFC:SolderJumper_2_Open', 60.96, B0[1] - 3.81, 180); pwr_at('JP2', '2', '+3V3')
place('TP3', 'NFC:TestPoint', 78.74, 144.78, 180, value='3V3', refpos=(81.28, 148.59, 'left'), valpos=(81.28, 151.13, 'left'))
pwr_at('TP3', '1', '+3V3')
place('TP4', 'NFC:TestPoint', 91.44, 147.32, 0, value='GND', refpos=(93.98, 143.51, 'left'), valpos=(93.98, 146.05, 'left'))
pwr_at('TP4', '1', 'GND')
text('Tweezer reset', 17.78, 165.1)
text('Bridge JP2 for ROM DFU', 43.18, 165.1)
text('SWD pads V/D/C/G', 74.93, 165.1)
text('(TP1/TP2 at U2)', 74.93, 168.91)
text('Logic-analyser taps on the NFC host bus', 17.78, 180.34)
for i, (tp, nm) in enumerate((('TP7', 'SPI1_MOSI'), ('TP8', 'SPI1_MISO'), ('TP9', 'SPI1_SCK'), ('TP10', 'NFC_IRQ'))):
    x = 22.86 + 20.32 * i; y = 187.96
    place(tp, 'NFC:TestPoint', x, y, 0, refpos=(x + 2.54, y - 3.81, 'left'), valpos=(x + 2.54, y - 1.27, 'left'))
    wire((x, y), (x, y + 2.54)); label(nm, (x, y + 2.54), 270)

# ============ Block C: NFC frontend ============
frame(220.98, 25.4, 360.68, 142.24, 'NFC frontend: ST25R300')
place('U1', 'NFC:ST25R300', 271.78, 99.06, 0, refpos=(276.86, 135.89, 'left'), valpos=(276.86, 138.43, 'left'))
for num, nm in (('1', 'NFC_IRQ'), ('2', 'SPI1_MISO'), ('31', 'SPI1_MOSI'), ('32', 'SPI1_SCK'), ('30', 'SPI1_NSS'), ('29', 'NFC_RST')):
    lab_at('U1', num, nm, 180)
lab_at('U1', '6', 'NFC_GPIO1', 180)
lab_at('U1', '9', 'NFC_GPIO2', 180)
for num, tp, nm in (('11', 'TP5', 'NFC_TAD1'), ('12', 'TP6', 'NFC_TAD2')):
    p = pin_xy('U1', num); m = (p[0] - 5.08, p[1]); q = (p[0] - 10.16, p[1]); wires(p, m, q); junction(m)
    place(tp, 'NFC:TestPoint', m[0], m[1], 0, refpos=(m[0] - 1.27, m[1] - 3.05, 'right'), valpos=(m[0] - 1.27, m[1] - 0.635, 'right'), val_hide=True)
    label(nm, q, 180)
p = pin_xy('U1', '23'); n1 = (p[0] + 5.08, p[1]); n2 = (p[0] + 12.7, p[1]); wires(p, n1, n2); junction(n1)
place('C33', 'NFC:C', n1[0], n1[1] + 3.81, 0); pwr_at('C33', '2', 'GND')
place('C34', 'NFC:C', n2[0], n2[1] + 3.81, 0); pwr_at('C34', '2', 'GND')
text('AGD = 1.5 V reference (V1 had it grounded)', 289.56, 129.54)
for num, nm in (('14', 'RFO1'), ('16', 'RFO2'), ('21', 'RFI1'), ('22', 'RFI2'), ('26', 'XTI'), ('27', 'XTO')):
    lab_at('U1', num, nm, 0)
pwr_at('U1', '13', '+5V')
for num, nm in (('19', 'VDD_TX'), ('18', 'VDD_DR'), ('20', 'VDD_A'), ('5', 'VDD_D')):
    lab_at('U1', num, nm, 90)
pwr_at('U1', '3', '+3V3')
pwr_at('U1', '33', 'GND')
text('TAD1/2: test pads (DS Fig. 3) + DNP links to MCU', 223.52, 139.7)
# supply decoupling row
dec = [('C22', ('pwr', '+5V')), ('C21', ('pwr', '+5V')), ('C20', ('pwr', '+5V')), ('FB1', None), ('C19', ('lab', 'VDD_TX')),
       ('C18', ('lab', 'VDD_TX')), ('C17', ('lab', 'VDD_DR')), ('C16', ('lab', 'VDD_A')), ('C15', ('lab', 'VDD_A')),
       ('C14', ('lab', 'VDD_D')), ('C13', ('lab', 'VDD_D')), ('C23', ('pwr', '+3V3'))]
for i, (r, top) in enumerate(dec):
    x = 231.14 + 10.16 * i
    if r == 'FB1':
        vpart('FB1', 'NFC:FerriteBead', x, 55.88, ('pwr', '+5V'), ('lab', 'VDD_TX'))
    else:
        vpart(r, 'NFC:C', x, 55.88, top, ('pwr', 'GND'))
text('VDD (5V)', 228.6, 38.1); text('TX supply via FB1', 261.62, 38.1); text('Internal regulator outputs', 292.1, 38.1)
text('VDDIO', 340.36, 38.1)
# crystal
Y = (335.28, 111.76)
place('Y1', 'NFC:Crystal_GND24', Y[0], Y[1], 0, value='27.12 MHz', refpos=(Y[0], Y[1] - 6.35, None), valpos=(Y[0], Y[1] - 3.81, None))
pwr_at('Y1', '2', 'GND')
pl = pin_xy('Y1', '1'); pr = pin_xy('Y1', '3')
nl = (pl[0] - 5.08, pl[1]); nr = (pr[0] + 5.08, pr[1])
wire(pl, nl); wire(pr, nr)
label('XTI', nl, 180); label('XTO', nr, 0)
place('C32', 'NFC:C', nl[0], nl[1] + 3.81, 0, refpos=(nl[0] - 2.54, nl[1] + 2.54, 'right'), valpos=(nl[0] - 2.54, nl[1] + 5.08, 'right')); pwr_at('C32', '2', 'GND')
place('C31', 'NFC:C', nr[0], nr[1] + 3.81, 0); pwr_at('C31', '2', 'GND')
text('Kyocera CX2016SA27120D0FLJG1', 317.5, 101.6)

# ============ Block D: RF network ============
frame(220.98, 147.32, 325.12, 246.38, 'EMC filter + fixed antenna match')
def chain(row, rfo, L, Lrot, Csh_a, Cs, Cb_sh, R, Rrot, Ctap, Crx, rfi, ant_pin, sh_dir, Cce, gpio, Ctrim):
    """sh_dir=+1: TX shunts hang down, RX tap row above. sh_dir=-1: mirror."""
    xs = 231.14
    label(rfo, (xs, row), 180)
    place(L, 'NFC:L', 237.49, row, Lrot)
    a, b = sorted([pin_xy(L, '1'), pin_xy(L, '2')])
    wire((xs, row), a)
    A = (251.46, row); wire(b, A); junction(A)
    def shunt(ref, x, node_pin, left=False):
        rot = 180 if (node_pin == '2') == (sh_dir > 0) else 0
        yc = row + 3.81 * sh_dir
        if left: place(ref, 'NFC:C', x, yc, rot, refpos=(x - 2.54, yc - 1.27, 'right'), valpos=(x - 2.54, yc + 1.27, 'right'))
        else: place(ref, 'NFC:C', x, yc, rot, refpos=(x + 2.54, yc - 1.27, 'left'), valpos=(x + 2.54, yc + 1.27, 'left'))
        gp = '1' if node_pin == '2' else '2'
        pwr_at(ref, gp, 'GND', rot=0 if sh_dir > 0 else 180)
    shunt(Csh_a, A[0], '2' if sh_dir > 0 else '1', left=True)
    cy = (row - 5.715, row - 3.175) if sh_dir > 0 else (row + 3.175, row + 5.715)
    place(Cs, 'NFC:C', 265.43, row, 90, refpos=(265.43, cy[0], None), valpos=(265.43, cy[1], None))
    J = (256.54, row); wire(A, J); wire(J, pin_xy(Cs, '1')); junction(J)
    yc = row + 3.81 * sh_dir
    place(Cce, 'NFC:C', J[0], yc, 0 if sh_dir > 0 else 180, refpos=(J[0] + 2.54, yc - 1.27, 'left'), valpos=(J[0] + 2.54, yc + 1.27, 'left'))
    far = pin_xy(Cce, '2')
    label(gpio, far, 270 if sh_dir > 0 else 90)
    Bn = (281.94, row); wire(pin_xy(Cs, '2'), (276.86, row)); wire((276.86, row), Bn); junction(Bn)
    shunt(Cb_sh, Bn[0], '2' if sh_dir > 0 else '1')
    T = (276.86, row); junction(T); shunt(Ctrim, T[0], '2' if sh_dir > 0 else '1', left=True)
    place(R, 'NFC:R', 290.83, row, Rrot)
    a, b = sorted([pin_xy(R, '1'), pin_xy(R, '2')])
    wire(Bn, a); wire(b, (298.45, row)); wire((298.45, row), pin_xy('AE1', ant_pin))
    rx_row = row - 10.16 * sh_dir
    corner = (Bn[0], rx_row)
    wire(Bn, corner)
    ty = (rx_row - 5.715, rx_row - 3.175) if sh_dir > 0 else (rx_row + 3.175, rx_row + 5.715)
    place(Ctap, 'NFC:C', 265.43, rx_row, 90, refpos=(265.43, ty[0], None), valpos=(265.43, ty[1], None))
    wire(pin_xy(Ctap, '2'), corner)
    X = (251.46, rx_row); wire(pin_xy(Ctap, '1'), X)
    label(rfi, X, 180)
    # RX shunt points away from the TX row; its node pin is pin 2
    rot = 0 if sh_dir > 0 else 180
    yc = rx_row - 3.81 * sh_dir
    place(Crx, 'NFC:C', X[0], yc, rot, refpos=(X[0] + 2.54, yc - 1.27, 'left'), valpos=(X[0] + 2.54, yc + 1.27, 'left'))
    pwr_at(Crx, '1', 'GND', rot=180 if sh_dir > 0 else 0)

y1, y2 = 177.8, 218.44
place('AE1', 'NFC:Antenna_Loop', 304.8, (y1 + y2) / 2, 0, value='30x76 mm, 3 turns', refpos=(313.69, 196.85, 'left'), valpos=(313.69, 199.39, 'left'))
# channel 1: shunts hang down toward the middle, RX tap row above
chain(y1, 'RFO1', 'L2', 270, 'C4', 'C6', 'C8', 'R3', 270, 'C12', 'C11', 'RFI1', '1', +1, 'C35', 'NFC_GPIO1', 'C37')
# channel 2: shunts rise toward the middle, RX tap row below
chain(y2, 'RFO2', 'L1', 90, 'C3', 'C5', 'C7', 'R2', 90, 'C9', 'C10', 'RFI2', '2', -1, 'C36', 'NFC_GPIO2', 'C38')
# RQ: ST's parallel Q-damping position, across the coil
place('R9', 'NFC:R', 298.45, (y1 + y2) / 2, 0, refpos=(295.91, (y1 + y2) / 2 - 1.27, 'right'), valpos=(295.91, (y1 + y2) / 2 + 1.27, 'right'))
a_, b_ = sorted([pin_xy('R9', '1'), pin_xy('R9', '2')], key=lambda p: p[1]); wire((298.45, y1), a_); wire(b_, (298.45, y2)); junction((298.45, y1)); junction((298.45, y2))

# ============ Notes ============
frame(327.66, 147.32, 405.13, 251.46, 'Design intent and notes')
notes = [
 'REV 2 DRAFT, derived from verified V1 netlist.',
 'Changes vs V1 (DS = ST25R300 DS14655 rev 2):',
 '1. AGD (pin 23) off GND: V1 traced it to ground, but DS',
 '   gives V_AGD 1.5 V and Fig. 3 decouples it to VSS.',
 '   C33/C34 values assumed; DS text gives none.',
 '2. TAD1/TAD2 to TP5/TP6, as in DS Fig. 3, plus DNP 0R',
 '   R7/R8 to PA0/PA2 (TIM2_CH1/CH3, verified): a hedge',
 '   in case ST documents a test-mode output on TAD.',
 '3. GPIO1/2 to PA8/PA9 (TIM1_CH1/CH2, verified in U575',
 '   AF table) via R5/R6, to capture the lm_gpio load-',
 '   modulation output in card emulation.',
 '4. C35/C36 DNP: CE matching caps per DS Fig. 3 note 1.',
 '   Fit R5/R6 OR C35/C36, not both: with a CE cap fitted',
 '   the GPIO sees RF (assumed).',
 '5. TP7-TP10: MOSI/MISO/SCLK/IRQ taps for a logic analyser.',
 '',
 'Not changed: the DS documents no transparent-mode pin',
 'mapping and no MCU_CLK pin; low-level work is register-',
 'level framing (parity/CRC off, nbtx). Timer capture is',
 'possible on PA6 (TIM3_CH1) and PA3 (TIM2_CH4).',
 '',
 'Antenna: fixed manual match, AAT deliberately unused.',
 '6. RF network per ST AN6092: EMC corner 11.7 -> 20.7 MHz',
 '   (C3/C4 220p), capacitive target 30-j6 ohm, RFI 2.4 Vpp',
 '   (C10/C11 220p). Values modelled for the 3-turn 30x76',
 '   coil + 0.2 mm ferrite: tune on first article with a VNA.',
 '   R2/R3 ~0.18 W each (modelled): 0603, 0.25 W type. C5-C9,',
 '   C12: C0G 100 V, 1%. C37/C38 = trim, DNP. R9 = RQ, DNP,',
 '   not on the board. MCU pins match the board (PB3/4/5).',
]
for i, ln in enumerate(notes):
    if ln: text(ln, 330.2, 159.4 + 3.0 * i)

# ---------------- emit ----------------
hdr = f'''(kicad_sch (version 20230121) (generator eeschema)
  (uuid {ROOT})
  (paper "A3")
  (title_block
    (title "NFC Input Module (Framework Laptop 16)")
    (date "2025-06-30")
    (rev "V2 draft")
    (comment 1 "Rev 2 draft 2026-12-14, derived from the verified V1 schematic")
    (comment 2 "Changes listed in the notes panel")
  )
  (lib_symbols
{lib_text()}
  )
'''
body = '\n'.join(items)
tail = f'''
  (sheet_instances (path "/" (page "1")))
)
'''
open('/home/claude/sch/rev2b/NFCInputModule_rev2.kicad_sch', 'w').write(hdr + body + tail)
print('ok', len(items), 'items')
