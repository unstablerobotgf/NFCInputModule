# Plots samples.csv from a prompted antenna recording: I/Q by step, then distance from empty and driver current over time.
import csv, math, sys
import matplotlib; matplotlib.use("Agg"); import matplotlib.pyplot as plt
src, out = sys.argv[1], sys.argv[2]
rows = [r for r in csv.DictReader(open(src)) if r["field"] == "1" and r["fine"] == "1"]
emp = [r for r in rows if r["step"] == "empty"]
i0 = sum(int(r["i"]) for r in emp) / len(emp); q0 = sum(int(r["q"]) for r in emp) / len(emp)
GROUPS = {"empty": ("#1d1d1d", ["empty", "empty_2", "empty_end"]), "hand": ("#c07a2c", ["hand_approach", "hand_hover", "hand_wave"]),
          "JavaCard": ("#6d9681", ["card_approach", "card_slide", "card_tilt"]), "card + hand": ("#3a6ea5", ["card_and_hand"])}
plt.rcParams.update({"font.family": "sans-serif", "font.size": 9, "axes.edgecolor": "#1d1d1d"})
fig = plt.figure(figsize=(12, 7.5)); gs = fig.add_gridspec(2, 2, width_ratios=[1, 1.6])
ax = fig.add_subplot(gs[:, 0])
for name, (c, steps) in GROUPS.items():
    rs = [r for r in rows if r["step"] in steps]
    ax.scatter([int(r["i"]) for r in rs], [int(r["q"]) for r in rs], s=6, c=c, alpha=.35, label=name, linewidths=0)
ax.plot(i0, q0, "o", mfc="none", mec="#1d1d1d", ms=10); ax.set_aspect("equal"); ax.set_xlabel("I (calibration steps)"); ax.set_ylabel("Q")
ax.set_title("I/Q by step (circle = empty at start)"); ax.legend(loc="lower left", markerscale=3, frameon=False)
t = [float(r["host_s"]) for r in rows]
ax2 = fig.add_subplot(gs[0, 1]); ax3 = fig.add_subplot(gs[1, 1], sharex=ax2)
ax2.plot(t, [math.hypot(int(r["i"]) - i0, int(r["q"]) - q0) for r in rows], lw=.8, c="#1d1d1d"); ax2.set_ylabel("distance from empty (steps)")
ax3.plot(t, [float(r["i_dr_ma"]) for r in rows], lw=.8, c="#1d1d1d"); ax3.set_ylabel("driver current (mA)"); ax3.set_xlabel("time (s)")
spans, cur = [], None
for r in rows:
    if cur is None or r["step"] != cur[0]: cur = [r["step"], float(r["host_s"]), float(r["host_s"])]; spans.append(cur)
    cur[2] = float(r["host_s"])
for name, a, b in spans:
    if name == "between": continue
    for x in (ax2, ax3): x.axvspan(a, b, color="#6d9681", alpha=.12, lw=0)
    ax2.text((a + b) / 2, ax2.get_ylim()[1] if False else 0, "", fontsize=7)
ymax = max(math.hypot(int(r["i"]) - i0, int(r["q"]) - q0) for r in rows)
for name, a, b in spans:
    if name != "between": ax2.text((a + b) / 2, ymax * 1.02, name.replace("_", " "), ha="center", va="bottom", fontsize=7, rotation=30)
ax2.set_ylim(0, ymax * 1.25)
for x in (ax, ax2, ax3): x.spines[["top", "right"]].set_visible(False)
fig.tight_layout(); fig.savefig(out, dpi=130)
print("empty point", round(i0, 1), round(q0, 1))
