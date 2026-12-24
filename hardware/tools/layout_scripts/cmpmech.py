import re,math,sys
tok=re.compile(r'\(|\)|"(?:[^"\\]|\\.)*"|[^\s()]+')
def parse(s):
    st=[[]]
    for m in tok.finditer(s):
        t=m.group()
        if t=='(': st.append([])
        elif t==')': x=st.pop(); st[-1].append(x)
        else: st[-1].append(t[1:-1] if t.startswith('"') else t)
    return st[0][0]
def find(n,k): return [c for c in n if isinstance(c,list) and c and c[0]==k]
def ref_of(fp):
    for p in find(fp,'property'):
        if p[1]=='Reference': return p[2]
    for p in find(fp,'fp_text'):
        if p[1]=='reference': return p[2]
def load(path):
    t=parse(open(path).read()); xs=[];ys=[]
    for gr in t:
        if isinstance(gr,list) and gr[0].startswith('gr_') and find(gr,'layer') and find(gr,'layer')[0][1]=='Edge.Cuts':
            for k in('start','end','mid','center'):
                for q in find(gr,k): xs.append(float(q[1])); ys.append(float(q[2]))
    return t,min(xs),max(xs),min(ys),max(ys)
for path,label in (('MinimalSmallInputModule.kicad_pcb','REFERENCE'),('/home/claude/pcb/board.kicad_pcb','YOURS')):
    t,x0,x1,y0,y1=load(path)
    print(f'== {label}: outline {x1-x0:.3f} x {y1-y0:.3f} mm')
    for fp in find(t,'footprint'):
        lib=fp[1]; r=ref_of(fp) or '?'; at=find(fp,'at')[0]; L=find(fp,'layer')[0][1]
        if any(k in lib for k in ('24929','Pogo','Spring','MountingHole','Logo','Antenna')) or r.startswith(('H','J')):
            pads=[(p[1],p[2],tuple(find(p,'size')[0][1:]),tuple(find(p,'drill')[0][1:]) if find(p,'drill') else ()) for p in find(fp,'pad')]
            print(f"   {r:5} {lib.split(':')[-1][:42]:42} {L:5} centre from top-left ({float(at[1])-x0:7.3f}, {float(at[2])-y0:7.3f}) rot {at[3] if len(at)>3 else 0} pads {pads[:2]}{'...' if len(pads)>2 else ''}")
    # edge shape summary: list Edge.Cuts primitives near the ends
    prims=[]
    for gr in t:
        if isinstance(gr,list) and gr[0].startswith('gr_') and find(gr,'layer') and find(gr,'layer')[0][1]=='Edge.Cuts':
            pts=[(round(float(q[1])-x0,3),round(float(q[2])-y0,3)) for k in('start','mid','end') for q in find(gr,k)]
            prims.append((gr[0],pts))
    print('   edge primitives:',len(prims))
    for p in prims: print('     ',p)
