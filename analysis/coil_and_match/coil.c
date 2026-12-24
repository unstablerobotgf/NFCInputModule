// Rectangular spiral: L by Neumann sum over filament elements; metal plate as a perfect image at distance 2*gap
#include <stdio.h>
#include <stdlib.h>
#include <math.h>
typedef struct { double x, y, dx, dy; } El;
int main(int c, char **v) {
    double W = atof(v[1]), H = atof(v[2]); int N = atoi(v[3]); double p = atof(v[4]), w = atof(v[5]), gap = atof(v[6]);
    double t = 0.035, ds = 0.25, gmd = 0.2235 * (w + t);       // mm
    El *e = malloc(sizeof(El) * 400000); int n = 0; double len = 0, area = 0;
    for (int k = 0; k < N; k++) {
        double x0 = k * p, y0 = k * p, x1 = W - k * p, y1 = H - k * p;
        double px[5] = {x0, x1, x1, x0, x0}, py[5] = {y0, y0, y1, y1, y0};
        area += (x1 - x0) * (y1 - y0);
        for (int s = 0; s < 4; s++) {
            double L = hypot(px[s + 1] - px[s], py[s + 1] - py[s]); int m = (int)ceil(L / ds); len += L;
            for (int i = 0; i < m; i++) { e[n].dx = (px[s + 1] - px[s]) / m; e[n].dy = (py[s + 1] - py[s]) / m;
                e[n].x = px[s] + e[n].dx * (i + 0.5); e[n].y = py[s] + e[n].dy * (i + 0.5); n++; }
        }
    }
    double Lf = 0, Mi = 0;
    for (int i = 0; i < n; i++) for (int j = 0; j < n; j++) {
        double dot = e[i].dx * e[j].dx + e[i].dy * e[j].dy; if (dot == 0) continue;
        double r2 = (e[i].x - e[j].x) * (e[i].x - e[j].x) + (e[i].y - e[j].y) * (e[i].y - e[j].y);
        Lf += dot / sqrt(r2 + gmd * gmd); Mi += dot / sqrt(r2 + 4 * gap * gap);
    }
    double k = 1e-7 * 1e-3;                                    // mu0/4pi, mm -> m
    double rac = len * 1e-3 / (5.8e7 * w * 1e-3 * 2 * 17.9e-6) * 0.5 * 1.4;  // skin depth 17.9 um at 13.56 MHz, both faces, x1.4 proximity (assumed)
    printf("%4.0fx%-4.0f N=%d  L_free %.3f uH  L_metal %.3f uH (%+.0f%%)  turns-area %.0f mm2  len %.0f mm  Rac %.2f ohm  Q_free %.0f\n",
           W, H, N, Lf * k * 1e6, (Lf - Mi) * k * 1e6, -100 * Mi / Lf, area, len, rac, 2 * M_PI * 13.56e6 * Lf * k / rac);
    return 0;
}
