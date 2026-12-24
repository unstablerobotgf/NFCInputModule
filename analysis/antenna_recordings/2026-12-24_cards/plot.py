# Plots card I/Q displacement (flat + slide steps) against the empty point, with hand-flat points from the re-check.
import csv, math, sys, re, statistics as st
import matplotlib; matplotlib.use("Agg"); import matplotlib.pyplot as plt
src, out = sys.argv[1], sys.argv[2]; hand = sys.argv[3] if len(sys.argv) > 3 else None
rows = [r for r in csv.DictReader(open(src)) if r["field"] == "1" and r["fine"] == "1"]
emp = [r for r in rows if r["step"] == "empty"]
i0 = st.median(int(r["i"]) for r in emp); q0 = st.median(int(r["q"]) for r in emp)
cards = sorted({int(m.group(1)) for r in rows for m in [re.match(r"card(\d+)_", r["step"])] if m})
plt.rcParams.update({"font.family": "sans-serif", "font.size": 9, "axes.edgecolor": "#1d1d1d"})
fig, (ax, ax2) = plt.subplots(1, 2, figsize=(13, 6.2), gridspec_kw={"width_ratios": [1.15, 1]})
cmap = plt.get_cmap("tab20")
for k, n in enumerate(cards):
    rs = [r for r in rows if r["step"] in (f"card{n}_flat", f"card{n}_slide")]
    ax.scatter([int(r["i"]) - i0 for r in rs], [int(r["q"]) - q0 for r in rs], s=5, color=cmap(k), alpha=.35, linewidths=0, label=f"card {n}")
    f = [r for r in rows if r["step"] == f"card{n}_flat"]
    di, dq = st.median(int(r["i"]) - i0 for r in f), st.median(int(r["q"]) - q0 for r in f)
    ax2.scatter(di, dq, s=60, color=cmap(k), edgecolors="#1d1d1d", linewidths=.5, zorder=3)
    ax2.annotate(f"{n}  {st.median(float(r['i_dr_ma']) for r in f):.0f} mA", (di, dq), xytext=(5, 4), textcoords="offset points", fontsize=8)
if hand:
    hr = [r for r in csv.DictReader(open(hand)) if r["field"] == "1" and r["fine"] == "1"]
    he = [r for r in hr if r["step"] == "empty"]; hi0 = st.median(int(r["i"]) for r in he); hq0 = st.median(int(r["q"]) for r in he)
    for s, lab in (("hand_a_flat", "hand A flat"), ("hand_b_flat", "hand B flat")):
        f = [r for r in hr if r["step"] == s]
        di, dq = st.median(int(r["i"]) - hi0 for r in f), st.median(int(r["q"]) - hq0 for r in f)
        ax2.scatter(di, dq, s=70, marker="s", color="#c07a2c", edgecolors="#1d1d1d", linewidths=.5, zorder=3)
        ax2.annotate(f"{lab}  {st.median(float(r['i_dr_ma']) for r in f):.0f} mA", (di, dq), xytext=(5, -10), textcoords="offset points", fontsize=8, color="#7a4a14")
for x in (ax, ax2):
    x.plot(0, 0, "o", mfc="none", mec="#1d1d1d", ms=10); x.axhline(0, c="#b3b3b3", lw=.6); x.axvline(0, c="#b3b3b3", lw=.6)
    x.set_aspect("equal"); x.set_xlabel("I - I(empty) (calibration steps)"); x.set_ylabel("Q - Q(empty)"); x.spines[["top", "right"]].set_visible(False)
ax.set_title("Cards flat and sliding"); ax.legend(loc="lower left", fontsize=7, markerscale=3, frameon=False, ncol=2)
ax2.set_title("Median when flat, with driver current (empty: %.0f mA)" % st.median(float(r["i_dr_ma"]) for r in emp))
fig.tight_layout(); fig.savefig(out, dpi=130)
