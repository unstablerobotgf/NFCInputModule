import subprocess, numpy as np, io, contextlib, math
from scipy.optimize import least_squares
with contextlib.redirect_stdout(io.StringIO()): exec(open('/home/claude/match.py').read().split('print(f"coil model')[0])
src=open('cases.py').read(); exec(src[src.index('SIG ='):src.index('def solve')])
E12=[10,12,15,18,22,27,33,39,47,56,68,82]
def solve(L,Rant,Zt,Lemc,Cemc,Crx,Qt=20):
    Rd=max(0.0,(w(f0)*L/Qt-Rant)/2); best=None
    def net(x): return network(f0,Lant=L,Rant=Rant,Cs=x[0]*1e-12,Cp=x[1]*1e-12,Rd=Rd,Crx=Crx,Lemc=Lemc,Cemc=Cemc,Qemc=40)
    def err(x): Zd=2*net(x)['Zin']; return [Zd.real-Zt.real,Zd.imag-Zt.imag]
    for a in np.linspace(20,400,12):
        for b in np.linspace(5,500,12):
            s=least_squares(err,[a,b],bounds=([2,0],[3000,3000]))
            if best is None or s.cost<best.cost: best=s
    n=net(best.x); Zd=2*n['Zin']; V1=4*4.6/np.pi; I1=V1/(Zd+1.26); P=0.5*np.real(V1*np.conj(I1))
    VA=I1*n['ZA']; VB=VA/n['ZA_load']*n['ZB']; Ia=abs(VB/n['ZB_load']); Vr=2*abs(VB*par(zC(Crx,f0),11.1e3)/n['Ztap'])
    return dict(Cs=best.x[0],Cp=best.x[1],Rd=Rd,Zd=Zd,P=P,Idc=P/4.6,Ia=Ia,Vr=Vr,VB=2*abs(VB),Iemc=abs(I1),ok=best.cost<1e-6)
print('EMC options: 270nH/680pF fc=%.1f MHz | 270nH/220pF fc=%.1f | 120nH/390pF fc=%.1f'%tuple(1/(2*np.pi*np.sqrt(l*c))/1e6 for l,c in ((270e-9,680e-12),(270e-9,220e-12),(120e-9,390e-12))))
for (N,tf) in ((4,0),(4,0.2),(3,0.2),(3,0.1),(2,0.2)):
    Lf,ln=neumann(30,76,N); Rcu=1.207*ln/722; r=stack(30,76,N,tf); L=(Lf+r[0])*1e-6; Rant=Rcu+r[1]
    for Zt in (17-6j,):
        for crx in (150,220,330,470,680,1000):
            m=solve(L,Rant,Zt,270e-9,220e-12,crx*1e-12)
            if m['Vr']<=2.6: break
        print(f"N{N} ferrite {tf}: L {L*1e6:.2f} uH R {Rant:.2f} Q0 {w(f0)*L/Rant:.0f} | Zt {Zt} -> Cs {m['Cs']:.1f} pF Cp {m['Cp']:.1f} pF Rd {m['Rd']:.2f} Crx {crx} pF | Zd {m['Zd']:.1f} I_DD {m['Idc']*1e3:.0f} mA P {m['P']:.2f} W I_RFO {m['Iemc']*1e3:.0f} mApk I_ant {m['Ia']*1e3:.0f} mApk V_RFI {m['Vr']:.2f} Vpp V_ant {m['VB']:.0f} Vpk diff | H@10mm {r[5]*m['Ia']/math.sqrt(2):.1f} A/m ok={m['ok']}")
