import numpy as np, matplotlib; matplotlib.use('Agg'); import matplotlib.pyplot as plt
from matplotlib import cm, colors
mu0=4e-7*np.pi; om=2*np.pi*13.56e6; W,H,N,p,w=0.030,0.076,3,0.001,0.000381
dk=8.0; kk=(np.arange(500)+0.5)*dk; KX,KY=np.meshgrid(kk,kk,indexing='ij'); K=np.hypot(KX,KY)
psi=sum(4*np.sin(KX*(W/2-q*p))*np.sin(KY*(H/2-q*p))/(KX*KY) for q in range(N))
def gamma(layers):
    t,mu,sg=layers[-1]; Y=np.sqrt(K**2+1j*om*mu0*mu*sg)/mu
    for t,mu,sg in layers[-2::-1]:
        g=np.sqrt(K**2+1j*om*mu0*mu*sg); Yl=g/mu; th=np.tanh(g*t); Y=Yl*(Y+Yl*th)/(Yl+Y*th)
    return (K-Y)/(K+Y)
MG=(0,1,6.6e6)
cases=[('No ferrite (596 mA pk)',gamma([(1.36e-3,1,0),MG]),0.596),('0.2 mm ferrite (360 mA pk)',gamma([(1.005e-3,1,0),(0.2e-3,150-5j,0),(0.155e-3,1,0),MG]),0.360)]
c0=4*dk*dk/(4*np.pi**2)
def hz(G,Ia,z,x,y):
    F=K*psi*(1+G)*np.exp(-K*z)/2*np.exp(-K**2*w**2/24)
    return np.abs(c0*(np.cos(np.outer(kk,x)).T@F@np.cos(np.outer(kk,y))))*Ia/np.sqrt(2)
# ---- top-down maps
x=np.linspace(-0.025,0.025,101); y=np.linspace(-0.05,0.05,201)
fig,ax=plt.subplots(1,6,figsize=(13,5.6),dpi=160,sharey=True)
for ci,(name,G,Ia) in enumerate(cases):
    for zi,z in enumerate((0.005,0.010,0.020)):
        Hm=hz(G,Ia,z,x,y); a=ax[ci*3+zi]
        im=a.pcolormesh(x*1e3,y*1e3,Hm.T,cmap='Blues',vmin=0,vmax=45,shading='auto',rasterized=True)
        cs=a.contour(x*1e3,y*1e3,Hm.T,levels=[1.5,7.5],colors=['#444444','#111111'],linewidths=[0.8,1.3],linestyles=['--','-']); a.clabel(cs,fmt={1.5:'1.5',7.5:'7.5'},fontsize=7)
        a.plot([-15,15,15,-15,-15],[-38,-38,38,38,-38],color='#b0b0b0',lw=0.8); a.set_aspect('equal')
        a.set_title(f'{z*1e3:.0f} mm up\ncentre {Hm[50,100]:.1f} A/m',fontsize=9); a.tick_params(labelsize=7)
        if zi==1: a.set_xlabel(name+'\nmm across the module',fontsize=9)
        print(name,f'z={z*1e3:.0f} mm centre {Hm[50,100]:.2f} peak {Hm.max():.2f}')
ax[0].set_ylabel('mm along the module',fontsize=9)
cb=fig.colorbar(im,ax=ax,fraction=0.025,pad=0.02); cb.set_label('|Hz|, A/m rms',fontsize=9); cb.ax.tick_params(labelsize=7)
fig.suptitle('30 x 76 mm, 3-turn coil over magnesium, 0.53 W drive: vertical field seen from above (grey box = coil; lines = ISO 14443 limits 1.5 and 7.5 A/m)',fontsize=10)
fig.savefig('/home/claude/fw/NFCInputModule_v8_field_topdown_3turn.png',bbox_inches='tight'); plt.close(fig)
# ---- isometric: height of the 1.5 A/m surface
xs=np.linspace(-0.045,0.045,91); ys=np.linspace(-0.065,0.065,131); zs=np.arange(1,71)*1e-3
fig=plt.figure(figsize=(13,6.6),dpi=160); norm=colors.Normalize(0,60)
for ci,(name,G,Ia) in enumerate(cases):
    vol=np.stack([hz(G,Ia,z,xs,ys) for z in zs]); ok=vol>=1.5
    top=np.where(ok.any(0), zs[len(zs)-1-np.argmax(ok[::-1],axis=0)]*1e3, np.nan)
    a=fig.add_subplot(1,2,ci+1,projection='3d'); a.set_proj_type('ortho')
    Xg,Yg=np.meshgrid(xs*1e3,ys*1e3,indexing='ij'); fc=cm.Blues(0.25+0.75*norm(np.nan_to_num(top))); fc[np.isnan(top)]=(0,0,0,0)
    a.plot_surface(Xg,Yg,np.nan_to_num(top),facecolors=fc,rstride=1,cstride=1,linewidth=0,antialiased=True,shade=False)
    for q in range(N):
        ca,cb_=15-q,38-q; a.plot([-ca,ca,ca,-ca,-ca],[-cb_,-cb_,cb_,cb_,-cb_],[0]*5,color='#333333',lw=0.9,zorder=10)
    a.plot([-17.1,16.7,16.7,-17.1,-17.1],[-65,-65,47.5,47.5,-65],[0]*5,color='#999999',lw=0.8)
    a.set_box_aspect((90,130,60)); a.set_zlim(0,60); a.view_init(elev=24,azim=-58)
    a.set_xlabel('mm across',fontsize=8); a.set_ylabel('mm along',fontsize=8); a.set_zlabel('mm above the coil',fontsize=8); a.tick_params(labelsize=7)
    a.set_title(f'{name}\nreaches {np.nanmax(top):.0f} mm, covers {np.isfinite(top).sum():.0f} mm2',fontsize=10)
    print(name,'iso 1.5 A/m: max height %.0f mm, footprint %.0f mm2, centre height %.0f mm'%(np.nanmax(top),np.isfinite(top).sum(),top[45,65]))
sm=cm.ScalarMappable(norm=norm,cmap=colors.LinearSegmentedColormap.from_list('b',cm.Blues(np.linspace(0.25,1,64)))); cb=fig.colorbar(sm,ax=fig.axes,fraction=0.02,pad=0.03); cb.set_label('height of the surface, mm',fontsize=9)
fig.suptitle('Surface where the vertical field equals 1.5 A/m rms (ISO 14443 minimum): a flat card works anywhere under it. 3-turn 30 x 76 coil, 0.53 W drive',fontsize=10)
fig.savefig('/home/claude/fw/NFCInputModule_v8_field_isometric_3turn.png',bbox_inches='tight')
