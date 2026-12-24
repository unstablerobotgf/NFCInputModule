import numpy as np, json, math
from scipy.optimize import least_squares
exec(open('/home/claude/match.py').read().split("print(f\"coil model")[0])
c=json.load(open('/home/claude/coil.json')); M=json.load(open('/home/claude/metal.json'))
R0=c['Rac']*1.4
def drive(n):
    Zd=2*n['Zin']; V1=4*4.6/np.pi; I1=V1/(Zd+2*0.63); P=0.5*np.real(V1*np.conj(I1))
    VA=I1*n['ZA']; VB=VA/n['ZA_load']*n['ZB']; Iant=VB/n['ZB_load']; Vr=VB*par(zC(n['Crx'],f0),11.1e3)/n['Ztap']
    return Zd,P/4.6,abs(Iant),2*abs(Vr)
def net(f,**kw):
    n=network(f,**kw); n['Crx']=kw.get('Crx',150e-12); return n
print('--- V1 match as built, coil over Mg plate ---')
for g in ('1.5','2.0','2.5','3.0','4.0'):
    L,Rm=M[g]; Zd,Idc,Ia,Vr=drive(net(f0,Lant=L,Rant=R0+Rm))
    print(f'gap {g} mm: Zdiff {Zd.real:6.2f}{Zd.imag:+7.2f}j ohm (ph {np.degrees(np.angle(Zd)):+4.0f} deg)  I_DC {Idc*1e3:4.0f} mA  I_ant {Ia*1e3:4.0f} mApk  V_RFI {Vr:4.2f} Vpp')
# field on axis 20 mm above coil centre, per amp, with and without image
exec(open('/home/claude/metal.py').read().split("sig_mg=")[0].split("def M_image")[0])
def Hz_axis(z, d=None):
    H=0.0
    for img,(sign,zoff) in enumerate([(1,0.0)]+([(-1,-2*d)] if d else [])):
        for a,b in segs:
            n=200; t=(np.arange(n)+0.5)/n; dl=(b-a)/n
            P=a[None,:]+t[:,None]*(b-a)[None,:]
            rx=-P[:,0]; ry=-P[:,1]; rz=z-zoff
            r3=(rx*rx+ry*ry+rz*rz)**1.5
            H+=sign*np.sum(dl[0]*ry-dl[1]*rx)/(4*math.pi)*np.mean(1/r3)*n/n if False else sign*np.sum((dl[0]*ry-dl[1]*rx)/(4*math.pi*r3))
    return abs(H)
for zmm in (10,20,30):
    h0=Hz_axis(zmm*1e-3); print(f'on-axis H at {zmm} mm per amp: free {h0:.1f} A/m', ' '.join(f'| gap {g}: {Hz_axis(zmm*1e-3,float(g)*1e-3)/h0*100:4.0f}%' for g in ('2.0','2.5','3.0')))
print('--- re-match: same EMC filter, solve Cs, Cp (and Rd for Q~20) for Zdiff = 17+0j ---')
for g in ('2.0','2.5','3.0'):
    L,Rm=M[g]; Rant=R0+Rm
    Rd=max(0.5,(w(f0)*L/20-Rant)/2)          # per-side damping to land loaded Q ~ 20
    def err(x):
        Zd=2*network(f0,Lant=L,Rant=Rant,Cs=x[0]*1e-12,Cp=x[1]*1e-12,Rd=Rd,Crx=330e-12)['Zin']
        return [Zd.real-17,Zd.imag]
    s=least_squares(err,[120,100],bounds=([5,0],[2000,2000]))
    Cs,Cp=s.x; n=net(f0,Lant=L,Rant=Rant,Cs=Cs*1e-12,Cp=Cp*1e-12,Rd=Rd,Crx=330e-12); Zd,Idc,Ia,Vr=drive(n)
    print(f'gap {g} mm (L {L*1e6:.2f} uH): Cs {Cs:5.1f} pF  Cp {Cp:5.1f} pF  Rd {Rd:4.2f} ohm -> Zdiff {Zd.real:.1f}{Zd.imag:+.1f}j, I_DC {Idc*1e3:.0f} mA, I_ant {Ia*1e3:.0f} mApk, V_RFI {Vr:.2f} Vpp (C10/C11=330p)')
print('--- re-match, seeded ---')
seed=[92.7,137.2]
for g in ('3.0','2.5','2.0','1.5'):
    L,Rm=M[g]; Rant=R0+Rm; Rd=max(0.5,(w(f0)*L/20-Rant)/2)
    def err(x):
        Zd=2*network(f0,Lant=L,Rant=Rant,Cs=x[0]*1e-12,Cp=x[1]*1e-12,Rd=Rd,Crx=330e-12)['Zin']
        return [Zd.real-17,Zd.imag]
    best=None
    for cs0 in np.linspace(60,200,15):
        for cp0 in np.linspace(60,300,13):
            s=least_squares(err,[cs0,cp0],bounds=([5,0],[2000,2000]))
            if best is None or s.cost<best.cost: best=s
    Cs,Cp=best.x; seed=list(best.x)
    n=net(f0,Lant=L,Rant=Rant,Cs=Cs*1e-12,Cp=Cp*1e-12,Rd=Rd,Crx=330e-12); Zd,Idc,Ia,Vr=drive(n)
    Qc=w(f0)*L/(Rant+2*Rd)
    print(f'gap {g} mm (L {L*1e6:.2f} uH): Cs {Cs:5.1f} pF  Cp {Cp:5.1f} pF  Rd {Rd:4.2f} ohm  Q {Qc:4.1f} -> Zdiff {Zd.real:.1f}{Zd.imag:+.1f}j, I_DC {Idc*1e3:.0f} mA, I_ant {Ia*1e3:.0f} mApk, V_RFI {Vr:.2f} Vpp')
