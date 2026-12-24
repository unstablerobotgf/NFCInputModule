import math, json
exec(open('/home/claude/fw/cmpmech.py').read().split("for path,label")[0])
t,x0,x1,y0,y1=load('/home/claude/pcb/board.kicad_pcb')
print(f'board origin x0={x0} y0={y0} (notch edge at y0)')
out={}
for fp in find(t,'footprint'):
    r=ref_of(fp); L=find(fp,'layer')[0][1]; at=find(fp,'at')[0]; fx,fy=float(at[1]),float(at[2]); rot=float(at[3]) if len(at)>3 else 0
    a=math.radians(-rot); xs=[];ys=[]
    for g in fp:
        if isinstance(g,list) and g[0] in('fp_line','fp_rect','fp_poly','fp_circle','fp_arc') and find(g,'layer') and 'CrtYd' in find(g,'layer')[0][1]:
            pts=[(float(q[1]),float(q[2])) for k in('start','end','center','mid') for q in find(g,k)]
            for p in find(g,'pts'):
                pts+=[(float(q[1]),float(q[2])) for q in p if isinstance(q,list) and q[0]=='xy']
            for px,py in pts: xs.append(fx+px*math.cos(a)-py*math.sin(a)); ys.append(fy+px*math.sin(a)+py*math.cos(a))
    if not xs: xs=[fx]; ys=[fy]
    out[r]=dict(layer=L,x=fx-x0,y=fy-y0,rot=rot,bb=[min(xs)-x0,min(ys)-y0,max(xs)-x0,max(ys)-y0],lib=fp[1].split(':')[-1])
json.dump(out,open('/home/claude/fw/fp.json','w'),indent=0)
for r,v in sorted(out.items(),key=lambda kv:kv[1]['bb'][1]):
    b=v['bb']; print(f"{r:5} {v['layer']:5} x {b[0]:6.2f}-{b[2]:6.2f}  y {b[1]:6.2f}-{b[3]:6.2f}  {v['lib'][:30]}")
