import numpy as np, math, json
mu0=4e-7*math.pi
# --- coil path from AE1 footprint (local coords, mm), F.Cu, w=0.381 ---
raw=[(-15,-25,15,-25),(-15,25,-15,-25),(-14,-24,14,-24),(-14,24,-14,-24),(-13,-23,13,-23),(-13,23,-13,-23),(-12,-22,12,-22),(-12,22,-12,-22),
(-11,-21,11,-21),(-11,21,-11,-21),(0,25,-15,25),(0.414213,24,-14,24),(0.828427,23,-13,23),(1.242641,22,-12,22),(1.414214,25,0.414213,24),
(1.656854,21,-11,21),(1.828427,24,0.828427,23),(2.071068,20,0,20),(2.242641,23,1.242641,22),(2.656855,22,1.656854,21),(3.071068,21,2.071068,20),
(11,-21,11,21),(11,21,3.071068,21),(12,-22,12,22),(12,22,2.656855,22),(13,-23,13,23),(13,23,2.242641,23),(14,-24,14,24),(14,24,1.828427,24),(15,-25,15,25),(15,25,1.414214,25)]
segs=[((a,b),(c,d)) for a,b,c,d in raw]
# order into one continuous path starting at pad1 (0,25)
def key(p): return (round(p[0],3),round(p[1],3))
adj={}
for s in segs:
    adj.setdefault(key(s[0]),[]).append(s); adj.setdefault(key(s[1]),[]).append(s)
path=[]; cur=(0.0,25.0); used=set()
while True:
    nxt=[s for s in adj.get(key(cur),[]) if id(s) not in used]
    if not nxt: break
    s=nxt[0]; used.add(id(s))
    a,b=(s[0],s[1]) if key(s[0])==key(cur) else (s[1],s[0])
    path.append((a,b)); cur=b
print('segments in path',len(path),'of',len(segs),'end at',cur)
# feed: B.Cu traces in board coords -> local (AE1 at 152.58619,71.202; local y = board y - 71.202)
ox,oy=152.58619,71.202
f1=[(152.07819,102.442),(151.97659,102.3404),(151.97659,96.8116),(152.58619,96.202)]   # to pad1
f2=[(153.09419,102.442),(153.22119,102.315),(153.22119,91.836998),(152.58619,91.201998)] # to pad2
F1=[((x-ox),(y-oy)) for x,y in f1]; F2=[((x-ox),(y-oy)) for x,y in f2]
# full loop: start of feed1 -> pad1 -> coil -> pad2 -> feed2 back (reverse)
loop=[(F1[i],F1[i+1],0.254) for i in range(3)] + [(a,b,0.381) for a,b in path] + [(F2[i+1],F2[i],0.254) for i in (2,1,0)]
T=0.0711
def Lself(l,w,t):  # Ruehli/Grover rectangular bar partial self inductance, l,w,t in m
    return mu0*l/(2*math.pi)*(math.log(2*l/(w+t))+0.5+0.2235*(w+t)/l)
gx,gw=np.polynomial.legendre.leggauss(24)
def Mutual(s1,s2):
    (a1,b1,_),(a2,b2,_)=s1,s2
    a1,b1,a2,b2=[np.array(p)*1e-3 for p in (a1,b1,a2,b2)]
    d1=b1-a1; d2=b2-a2; l1=np.linalg.norm(d1); l2=np.linalg.norm(d2)
    dot=np.dot(d1,d2)/(l1*l2)
    if abs(dot)<1e-9: return 0.0
    u=(gx+1)/2; wts=gw/2
    P=a1[None,:]+u[:,None]*d1[None,:]; Q=a2[None,:]+u[:,None]*d2[None,:]
    R=np.linalg.norm(P[:,None,:]-Q[None,:,:],axis=2); R=np.maximum(R,1e-6)
    return mu0/(4*math.pi)*dot*l1*l2*np.sum(wts[:,None]*wts[None,:]/R)
def total_L(segl):
    L=0.0
    for i,s in enumerate(segl):
        l=math.dist(s[0],s[1])*1e-3; L+=Lself(l,s[2]*1e-3,T*1e-3)
        for j in range(i+1,len(segl)): L+=2*Mutual(s,segl[j])
    return L
Lcoil=total_L([(a,b,0.381) for a,b in path])
Lloop=total_L(loop)
length=sum(math.dist(a,b) for a,b in path)
print(f'coil track length {length:.1f} mm')
print(f'L coil only      = {Lcoil*1e6:.3f} uH')
print(f'L coil + feeds   = {Lloop*1e6:.3f} uH')
# AC resistance at 13.56 MHz
rho=1.72e-8; f=13.56e6; delta=math.sqrt(rho/(math.pi*f*mu0))
w=0.381e-3; t=T*1e-3
Rdc=rho*length*1e-3/(w*t)
Rac=rho*length*1e-3/(2*delta*(w+t)-4*delta**2)
fl=sum(math.dist(s[0],s[1]) for s in loop[:3]+loop[-3:])
Rfeed=rho*fl*1e-3/(2*delta*(0.254e-3+t)-4*delta**2)
print(f'skin depth {delta*1e6:.1f} um; Rdc {Rdc:.3f} ohm; Rac(skin) coil {Rac:.3f} ohm + feeds {Rfeed:.3f}')
json.dump({'L':Lloop,'Lcoil':Lcoil,'Rac':Rac+Rfeed,'Rdc':Rdc,'len_mm':length},open('/home/claude/coil.json','w'))
