import numpy as np, math, json
exec(open('/home/claude/coil.py').read().split("def total_L")[0])   # reuse path/loop geometry + Lself
mu0=4e-7*math.pi; f=13.56e6; om=2*math.pi*f
L0=json.load(open('/home/claude/coil.json'))['L']; R0=json.load(open('/home/claude/coil.json'))['Rac']*1.4
segs=[(np.array(a,float)*1e-3,np.array(b,float)*1e-3) for a,b,_ in loop]
gx,gw=np.polynomial.legendre.leggauss(32); u=(gx+1)/2; wt=gw/2
def M_image(h):   # mutual between loop and itself displaced by h (m) in z, same current direction
    M=0.0
    for a1,b1 in segs:
        d1=b1-a1; l1=np.linalg.norm(d1); P=a1+u[:,None]*d1
        for a2,b2 in segs:
            d2=b2-a2; l2=np.linalg.norm(d2); dot=np.dot(d1,d2)/(l1*l2)
            if abs(dot)<1e-9: continue
            Q=a2+u[:,None]*d2
            R=np.sqrt(np.sum((P[:,None,:]-Q[None,:,:])**2,axis=2)+h*h)
            M+=mu0/(4*math.pi)*dot*l1*l2*np.sum(wt[:,None]*wt[None,:]/R)
    return M
def Ht_at_plane(d, X, Y):   # Biot-Savart tangential H of the loop (1 A) on plane z=-d
    Hx=np.zeros_like(X); Hy=np.zeros_like(X); Hz=np.zeros_like(X)
    for a,b in segs:
        n=max(4,int(np.linalg.norm(b-a)/2e-4))
        t=(np.arange(n)+0.5)/n; dl=(b-a)/n
        for k in range(n):
            p=a+t[k]*(b-a)
            rx=X-p[0]; ry=Y-p[1]; rz=-d
            r3=(rx*rx+ry*ry+rz*rz)**1.5
            # dl x r, dl in plane (dlz=0)
            Hx+= (dl[1]*rz)/(4*math.pi*r3); Hy+= (-dl[0]*rz)/(4*math.pi*r3)
    return Hx,Hy
sig_mg=6.6e6     # AZ91D magnesium alloy, ~15 uohm-cm (assumed typical)
delta=1/math.sqrt(math.pi*f*mu0*sig_mg); Rs=1/(sig_mg*delta)
print(f'Mg alloy: sigma {sig_mg:.1e} S/m, skin depth {delta*1e6:.0f} um, Rs {Rs*1e3:.2f} mohm/sq')
res={}
xs=np.arange(-45e-3,45e-3,0.25e-3); ys=np.arange(-60e-3,70e-3,0.25e-3); X,Y=np.meshgrid(xs,ys)
for d_mm in (1.2,1.355):
    d=d_mm*1e-3
    Leff=L0-M_image(2*d)          # image current opposite -> subtract mutual at 2d
    Hx,Hy=Ht_at_plane(d,X,Y)
    K2=(2*Hx)**2+(2*Hy)**2         # surface current density^2 per 1 A (perfect-conductor approx)
    Rloss=Rs*np.sum(K2)*(0.25e-3)**2
    Q=om*Leff/(R0+Rloss)
    res[d_mm]=(Leff,Rloss)
    print(f'gap {d_mm:3.1f} mm: L_eff {Leff*1e6:5.3f} uH ({(Leff/L0-1)*100:+5.1f}%)  R_metal {Rloss:5.2f} ohm  coil Q {Q:5.1f} (free space {om*L0/R0:.0f})')
json.dump({str(k):v for k,v in res.items()},open('/home/claude/metal2.json','w'))
