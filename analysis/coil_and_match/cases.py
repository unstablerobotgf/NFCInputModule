import subprocess, numpy as np, json, math, io, contextlib
from scipy.optimize import least_squares
with contextlib.redirect_stdout(io.StringIO()): exec(open('/home/claude/match.py').read().split('print(f"coil model')[0])
SIG = 6.6e6            # Mg alloy conductivity, S/m (assumed, AZ91-class)
MU = (150, 5)          # ferrite mu', mu'' at 13.56 MHz (assumed "low loss" NFC sheet)
BOARD, GAP = 0.955 + 0.05, 1.36   # coil-to-ferrite face (board + adhesive), coil-to-metal (mm)
def stack(W, H, N, tf):
    lay = [(GAP, 1, 0, 0)] if tf == 0 else [(BOARD, 1, 0, 0), (tf, MU[0], MU[1], 0), (GAP - BOARD - tf, 1, 0, 0)]
    lay.append((0, 1, 0, SIG)); a = [str(x) for l in lay for x in l]
    return [float(x) for x in subprocess.run(['./stack', str(W), str(H), str(N), '1.0', '0.381', str(len(lay))] + a, capture_output=True, text=True).stdout.split()]
def neumann(W, H, N):
    o = subprocess.run(['./coil', str(W), str(H), str(N), '1.0', '0.381', '1.36'], capture_output=True, text=True).stdout
    return float(o.split('L_free')[1].split()[0]), float(o.split('len')[1].split()[0])
def solve(L, Rant, target, Crx=330e-12, Qt=20):
    Rd = max(0.0, (w(f0) * L / Qt - Rant) / 2); best = None
    def err(x):
        Zd = 2 * network(f0, Lant=L, Rant=Rant, Cs=x[0] * 1e-12, Cp=x[1] * 1e-12, Rd=Rd, Crx=Crx)['Zin']; return [Zd.real - target, Zd.imag]
    for cs0 in np.linspace(30, 300, 10):
        for cp0 in np.linspace(20, 400, 10):
            s = least_squares(err, [cs0, cp0], bounds=([3, 0], [3000, 3000]))
            if best is None or s.cost < best.cost: best = s
    Cs, Cp = best.x; n = network(f0, Lant=L, Rant=Rant, Cs=Cs * 1e-12, Cp=Cp * 1e-12, Rd=Rd, Crx=Crx)
    Zd = 2 * n['Zin']; V1 = 4 * 4.6 / np.pi; I1 = V1 / (Zd + 1.26); P = 0.5 * np.real(V1 * np.conj(I1))
    VA = I1 * n['ZA']; VB = VA / n['ZA_load'] * n['ZB']; Ia = abs(VB / n['ZB_load']); Vr = 2 * abs(VB * par(zC(Crx, f0), 11.1e3) / n['Ztap'])
    return dict(Cs=Cs, Cp=Cp, Rd=Rd, Zd=Zd, P=P, Idc=P / 4.6, Ia=Ia, Vr=Vr, ok=best.cost < 1e-6)
print('coil       ferrite |  L uH  R_cu  R_stack  Q0 |  Cs pF  Cp pF  Rd ohm  Crx pF | I_ant mApk  V_RFI Vpp | P_cu  P_stack  P_damp (W of %.2f) | H@5 H@10 H@20 mm (A/m rms) | free-space ratio @10mm | flux linked at 10 mm, nWb pk: full-size card, 25 mm tag')
for (W, H, N) in ((30, 50, 5), (30, 76, 5), (30, 76, 4)):
    Lf, ln = neumann(W, H, N); Rcu = 1.207 * ln / 722.0
    for tf in (0, 0.1, 0.2):
        r = stack(W, H, N, tf); dL, dR = r[0], r[1]; L = (Lf + dL) * 1e-6
        for crx in (330e-12, 470e-12, 680e-12):
            m = solve(L, Rcu + dR, 17, Crx=crx)
            if m['Vr'] < 2.5: break
        i2 = 0.5 * m['Ia'] ** 2; hh = [r[3 + 2 * q] * m['Ia'] / math.sqrt(2) for q in range(3)]
        print(f"{W}x{H} N{N}  {('none' if tf == 0 else f'{tf} mm'):7s} | {L*1e6:5.2f} {Rcu:5.2f} {dR:7.2f} {w(f0)*L/(Rcu+dR):4.0f} | {m['Cs']:6.1f} {m['Cp']:6.1f} {m['Rd']:6.2f} {crx*1e12:6.0f} | {m['Ia']*1e3:8.0f} {m['Vr']:10.2f} | {i2*Rcu:5.2f} {i2*dR:7.2f} {i2*2*m['Rd']:7.2f}  ({m['P']:.2f}) | {hh[0]:5.2f} {hh[1]:5.2f} {hh[2]:5.2f} | {r[5]/r[6]*100:4.0f}% | {r[9]*m['Ia']:6.1f} {r[10]*m['Ia']:6.1f}")
