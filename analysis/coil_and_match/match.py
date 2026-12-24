import numpy as np, json, math
c=json.load(open('/home/claude/coil.json'))
w=lambda f:2*np.pi*f
def zL(L,f,Q=None,R=None):
    z=1j*w(f)*L
    if Q: z+=w(f)*L/Q
    if R is not None: z+=R
    return z
def zC(C,f,esr=0.0): return 1/(1j*w(f)*C)+esr
par=lambda a,b:a*b/(a+b)
def network(f, Lant=c['L'], Rant=c['Rac']*1.4, Cpar=2e-12, Lemc=270e-9, Qemc=40, Cemc=680e-12, Cs=76e-12, Cp=63e-12, Rd=3.83,
            Ctap=10e-12, Crx=150e-12, Rrfi=11.1e3):
    """Differential half-circuit (virtual ground at coil centre). Returns Z seen by one RFO, and node helpers."""
    # antenna half: Lant/2 + Rant/2, with coil self-capacitance (Cpar across full coil -> 2*Cpar per half to VG)
    Zah=par(zL(Lant/2,f,R=Rant/2), zC(2*Cpar,f))
    ZB_load=Rd+Zah                                     # from node B toward antenna
    Ztap=zC(Ctap,f)+par(zC(Crx,f),Rrfi)                # RX divider to ground
    ZB=par(par(ZB_load,zC(Cp,f)),Ztap)                 # node B to ground
    ZA_load=zC(Cs,f)+ZB
    ZA=par(ZA_load,zC(Cemc,f))
    Zin=zL(Lemc,f,Q=Qemc)+ZA
    return dict(Zin=Zin,ZA=ZA,ZA_load=ZA_load,ZB=ZB,ZB_load=ZB_load,Ztap=Ztap,Zah=Zah)
f0=13.56e6
def report(tag, **kw):
    n=network(f0,**kw); Zd=2*n['Zin']
    # drive: bridge square wave, each side 0..Vdr, Rout per side
    Vdr=4.6; Rout=0.63
    V1=4*Vdr/np.pi                     # differential fundamental amplitude (V peak)
    I1=V1/(Zd+2*Rout)                  # RFO current amplitude (A pk)
    P=0.5*np.real(V1*np.conj(I1))      # power from VDD_DR at fundamental
    Idc=P/Vdr
    # node voltages (half circuit, amplitude relative to virtual ground)
    VA=I1*n['ZA']; Icap=VA/n['ZA_load']; VB=Icap*n['ZB']
    Iant=VB/n['ZB_load']
    Vrfi=VB*par(zC(150e-12,f0),11.1e3)/n['Ztap']
    Pant=0.5*abs(Iant)**2*(kw.get('Rant',c['Rac']*1.4))   # power into coil copper
    print(f"{tag:34s} Zdiff = {Zd.real:6.2f} {Zd.imag:+7.2f}j ohm |Z| {abs(Zd):5.1f} ph {np.degrees(np.angle(Zd)):+5.1f} deg | "
          f"I_RFO {abs(I1)*1e3:4.0f} mApk  I_DC~{Idc*1e3:4.0f} mA  P {P:4.2f} W | I_ant {abs(Iant)*1e3:4.0f} mApk | "
          f"V_RFI {2*abs(Vrfi):4.2f} Vpp")
    return Zd
print(f"coil model: L={c['L']*1e6:.3f} uH, R_ac(skin)={c['Rac']:.3f} ohm (x1.4 proximity assumed)")
Zd=report('nominal')
for L in (1.8e-6,2.2e-6): report(f'L_ant {L*1e6:.1f} uH (+-10%)', Lant=L)
for cp in (0.5e-12,5e-12): report(f'C_self {cp*1e12:.1f} pF', Cpar=cp)
report('R_ant x1 (skin only)', Rant=c['Rac']); report('R_ant x2', Rant=c['Rac']*2)
# frequency sweep: find series resonance near f0 (X=0) and harmonic impedances
fs=np.linspace(8e6,25e6,17001); Z=np.array([2*network(f)['Zin'] for f in fs])
zc=[fs[i] for i in range(1,len(fs)) if np.sign(Z[i].imag)!=np.sign(Z[i-1].imag)]
print('X=0 crossings (MHz):',[round(x/1e6,3) for x in zc])
for h in (3,5):
    zh=2*network(h*f0)['Zin']; print(f'harmonic {h}: |Zdiff| {abs(zh):6.1f} ohm, ph {np.degrees(np.angle(zh)):+.0f} deg')
# back-solve: antenna L that puts X=0 exactly at 13.56 MHz with these caps
Ls=np.linspace(1.2e-6,3.2e-6,4001); X=np.array([ (2*network(f0,Lant=L)['Zin']).imag for L in Ls])
i=np.argmin(abs(X)); print(f'antenna L for X=0 at 13.56 MHz: {Ls[i]*1e6:.3f} uH (R at that L = {(2*network(f0,Lant=Ls[i])["Zin"]).real:.2f} ohm)')
# loaded Q of the coil branch and 3 dB bandwidth of antenna current
Rtot=2*3.83+c['Rac']*1.4; Q=w(f0)*c['L']/Rtot; print(f'coil Q unloaded {w(f0)*c["L"]/(c["Rac"]*1.4):.0f}, with 2x3.83R damping Q~{Q:.1f}, BW~{f0/Q/1e3:.0f} kHz')
# EMC filter corner
print(f"EMC LC f0 = {1/(2*np.pi*np.sqrt(270e-9*680e-12))/1e6:.2f} MHz")
np.save('/home/claude/sweep.npy',np.vstack([fs,Z.real,Z.imag]))
