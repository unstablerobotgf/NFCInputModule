import math,re
exec(open('/home/claude/fw/cmpmech.py').read().split("for path,label")[0])
import sys
t,x0,x1,y0,y1=load(sys.argv[1] if len(sys.argv)>1 else '/home/claude/pcb/board.kicad_pcb')
def zone(y):  # y = distance from notch edge (mm) -> allowed bottom height
    if y<3.0: return 0.0,'tab'
    if y<8.0: return 0.0,'foam pad'
    if y<88.4: return 0.4,'main'
    if y<106.4: return 1.2,'tall band'
    if y<115.4: return 0.4,'pre-pogo'
    return 0.0,'pogo/nut'
# max body heights by footprint (mm). QFNs verified from datasheets; others typical-max for the package (assumed)
H={'R_0603':0.50,'R_0402':0.40,'QFN-32':0.60,'QFN-48':0.60,'UFQFPN':0.60,'Crystal_SMD_2016':0.50,'0201':0.33,'0402':0.55,'0603':0.95,'0805':1.35,'SOD-882':0.50,'SOD-923':0.40,
   'SOD-523':0.70,'SOD-323':1.10,'SOT-23':1.20,'TestPoint':0.0,'SolderJumper':0.0,'Pogo':0.0,'24929':None,'MountingHole':0.0,'L_0402':0.55,'L_0603':0.95}
def hof(lib):
    for k,v in H.items():
        if k in lib: return v
    return None
rows=[]
for fp in find(t,'footprint'):
    L=find(fp,'layer')[0][1]
    if L!='B.Cu': continue
    lib=fp[1].split(':')[-1]; r=ref_of(fp)
    at=find(fp,'at')[0]; fx,fy=float(at[1]),float(at[2]); rot=math.radians(float(at[3]) if len(at)>3 else 0)
    ys=[]
    for g in fp:
        if isinstance(g,list) and g[0] in('fp_line','fp_rect','fp_circle','fp_poly') and find(g,'layer') and 'CrtYd' in find(g,'layer')[0][1]:
            for k in('start','end','center'):
                for q in find(g,k):
                    px,py=float(q[1]),float(q[2]); ys.append(fy+px*math.sin(-rot)+py*math.cos(-rot))
            for p in find(g,'pts'):
                for q in p:
                    if isinstance(q,list) and q[0]=='xy':
                        px,py=float(q[1]),float(q[2]); ys.append(fy+px*math.sin(-rot)+py*math.cos(-rot))
    if not ys: ys=[fy]
    ya,yb=min(ys)-y0,max(ys)-y0
    zs=[zone(y) for y in (ya,(ya+yb)/2,yb)]; lim=min(z[0] for z in zs); zn='/'.join(sorted(set(z[1] for z in zs)))
    h=hof(lib); rows.append((ya,r,lib,h,lim,zn,yb))
bad=0
for ya,r,lib,h,lim,zn,yb in sorted(rows):
    flag='' if h is None or h<=lim+1e-9 else 'OVER'
    if flag: bad+=1
    print(f'{r:5} {lib[:40]:40} {ya:6.1f}-{yb:6.1f} mm  zone {zn:18} limit {lim:.1f}  part {"?" if h is None else f"{h:.2f}"}  {flag}')
print('parts over their zone limit:',bad)
