import numpy as np, matplotlib; matplotlib.use('Agg'); import matplotlib.pyplot as plt
mu0=4e-7*np.pi; om=2*np.pi*13.56e6; W,H,N,p,w=0.030,0.076,5,0.001,0.000381
dk=8.0; kk=(np.arange(500)+0.5)*dk; KX,KY=np.meshgrid(kk,kk,indexing='ij'); K=np.hypot(KX,KY)
psi=sum(4*np.sin(KX*(W/2-q*p))*np.sin(KY*(H/2-q*p))/(KX*KY) for q in range(N))
def gamma(layers):
    t,mu,sg=layers[-1]; Y=np.sqrt(K**2+1j*om*mu0*mu*sg)/mu
    for t,mu,sg in layers[-2::-1]:
        g=np.sqrt(K**2+1j*om*mu0*mu*sg); Yl=g/mu; th=np.tanh(g*t); Y=Yl*(Y+Yl*th)/(Yl+Y*th)
    return (K-Y)/(K+Y)
MG=(0,1,6.6e6)
cases=[('No ferrite, 563 mA pk',gamma([(1.36e-3,1,0),MG]),0.563),('0.2 mm ferrite, 311 mA pk',gamma([(1.005e-3,1,0),(0.2e-3,150-5j,0),(0.155e-3,1,0),MG]),0.311)]
x=np.linspace(-0.025,0.025,101); y=np.linspace(-0.05,0.05,201); Cx=np.cos(np.outer(kk,x)); Cy=np.cos(np.outer(kk,y))
fig,ax=plt.subplots(1,6,figsize=(13,5.6),dpi=160,sharey=True); vmax=45
for ci,(name,G,Ia) in enumerate(cases):
    for zi,z in enumerate((0.005,0.010,0.020)):
        F=K*psi*(1+G)*np.exp(-K*z)/2*np.exp(-K**2*w**2/24)
        Hm=np.abs(4*dk*dk/(4*np.pi**2)*(Cx.T@F@Cy))*Ia/np.sqrt(2)
        a=ax[ci*3+zi]; im=a.pcolormesh(x*1e3,y*1e3,Hm.T,cmap='Blues',vmin=0,vmax=vmax,shading='auto',rasterized=True)
        cs=a.contour(x*1e3,y*1e3,Hm.T,levels=[1.5,7.5],colors=['#444444','#111111'],linewidths=[0.8,1.3],linestyles=['--','-'])
        a.clabel(cs,fmt={1.5:'1.5',7.5:'7.5'},fontsize=7)
        a.plot([-15,15,15,-15,-15],[-38,-38,38,38,-38],color='#b0b0b0',lw=0.8)
        a.set_aspect('equal'); a.set_title(f'{z*1e3:.0f} mm up\npeak {Hm.max():.1f} A/m',fontsize=9); a.tick_params(labelsize=7)
        if zi==1: a.set_xlabel(name+'\nmm across the module',fontsize=9)
        print(name,z,'centre %.2f peak %.2f A/m rms, area >=1.5 A/m: %.0f mm2'%(Hm[50,100],Hm.max(),(Hm>=1.5).sum()*0.25))
ax[0].set_ylabel('mm along the module',fontsize=9)
cb=fig.colorbar(im,ax=ax,fraction=0.025,pad=0.02); cb.set_label('|Hz|, A/m rms',fontsize=9); cb.ax.tick_params(labelsize=7)
fig.suptitle('30 x 76 mm, 5-turn coil over magnesium at 0.94 W drive: vertical field above the coil (grey box = coil outline; lines = ISO 14443 1.5 and 7.5 A/m)',fontsize=10)
fig.savefig('/home/claude/fw/NFCInputModule_v4_nearfield.png',bbox_inches='tight')
