#include <stdint.h>
#include <stdlib.h>
#include <math.h>
typedef struct { double f; int k; } HN;
// A* over nl layers of W x H cells; returns path length (goal first), or -1
int astar(int nl, int W, int H, const uint8_t *blk, const uint8_t *vb, const uint8_t *st, const uint8_t *gl,
          const double *pen, const float *mult, double viac, const int *tb, int *out, int maxlen) {
    long N = (long)nl * W * H; double *g = malloc(N * sizeof(double)); int *prev = malloc(N * sizeof(int));
    uint8_t *closed = calloc(N, 1); long cap = 1 << 20, n = 0; HN *hp = malloc(cap * sizeof(HN));
    for (long k = 0; k < N; k++) { g[k] = 1e18; prev[k] = -1; }
    #define HEUR(i, j) ({ double dx = fmax(fmax(tb[0] - (i), 0), (i) - tb[2]), dy = fmax(fmax(tb[1] - (j), 0), (j) - tb[3]); sqrt(dx * dx + dy * dy); })
    #define PUSH(ff, kk) { if (n == cap) { cap *= 2; hp = realloc(hp, cap * sizeof(HN)); } long c = n++; \
        while (c > 0) { long p = (c - 1) / 2; if (hp[p].f <= (ff)) break; hp[c] = hp[p]; c = p; } hp[c].f = (ff); hp[c].k = (kk); }
    for (long k = 0; k < N; k++) if (st[k]) { g[k] = 0; int r = k % (W * H); PUSH(HEUR(r % W, r / W), (int)k); }
    static const int DI[8] = {1, -1, 0, 0, 1, 1, -1, -1}, DJ[8] = {0, 0, 1, -1, 1, -1, 1, -1};
    int goal = -1;
    while (n > 0) {
        HN top = hp[0]; HN last = hp[--n]; long c = 0;
        while (1) { long a = 2 * c + 1; if (a >= n) break; if (a + 1 < n && hp[a + 1].f < hp[a].f) a++; if (last.f <= hp[a].f) break; hp[c] = hp[a]; c = a; }
        hp[c] = last;
        int k = top.k; if (closed[k]) continue; closed[k] = 1;
        if (gl[k]) { goal = k; break; }
        int li = k / (W * H), r = k % (W * H), i = r % W, j = r / W;
        for (int m = 0; m < 8; m++) {
            int ni = i + DI[m], nj = j + DJ[m]; if (ni < 0 || nj < 0 || ni >= W || nj >= H) continue;
            int nk = li * W * H + nj * W + ni; if (blk[nk] || closed[nk]) continue;
            double ng = g[k] + (m < 4 ? 1.0 : 1.41421356) * pen[li] * mult[nk];
            if (ng < g[nk]) { g[nk] = ng; prev[nk] = k; PUSH(ng + HEUR(ni, nj), nk); }
        }
        if (!vb[r]) for (int l2 = 0; l2 < nl; l2++) { if (l2 == li) continue; int nk = l2 * W * H + r; if (closed[nk]) continue;
            double ng = g[k] + viac; if (ng < g[nk]) { g[nk] = ng; prev[nk] = k; PUSH(ng + HEUR(i, j), nk); } }
    }
    int len = -1;
    if (goal >= 0) { len = 0; for (int k = goal; k >= 0 && len < maxlen; k = prev[k]) out[len++] = k; }
    free(g); free(prev); free(closed); free(hp); return len;
}
