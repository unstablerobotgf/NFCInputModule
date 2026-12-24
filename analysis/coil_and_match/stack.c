// Rectangular spiral over a layered stack (spectral-domain, TE): dZ = jw*mu0/(4pi^2) * Int k^2|psi|^2 Gamma(k)/(2k) d2k
// args: W H N pitch w  nlayers {t_mm mur' mur'' sigma}...  (last layer = half-space, t ignored)
#include <stdio.h>
#include <stdlib.h>
#include <math.h>
#include <complex.h>
int main(int c, char **v) {
    double W = atof(v[1]) * 1e-3, H = atof(v[2]) * 1e-3; int N = atoi(v[3]); double p = atof(v[4]) * 1e-3, w = atof(v[5]) * 1e-3;
    int nl = atoi(v[6]); double t[8], sg[8]; double complex mu[8];
    for (int i = 0; i < nl; i++) { t[i] = atof(v[7 + 4 * i]) * 1e-3; mu[i] = atof(v[8 + 4 * i]) - I * atof(v[9 + 4 * i]); sg[i] = atof(v[10 + 4 * i]); }
    const double mu0 = 4e-7 * M_PI, om = 2 * M_PI * 13.56e6, dk = 4.0, kmax = 9000.0; int n = (int)(kmax / dk);
    // Gamma depends on |k| only: tabulate
    int nt = 20000; double dkt = kmax * 1.5 / nt; double complex *G = malloc(sizeof(double complex) * (nt + 2));
    for (int i = 0; i <= nt + 1; i++) { double k = (i + 1e-6) * dkt; double complex Y = csqrt(k * k + I * om * mu0 * mu[nl - 1] * sg[nl - 1]) / mu[nl - 1];
        for (int l = nl - 2; l >= 0; l--) { double complex g = csqrt(k * k + I * om * mu0 * mu[l] * sg[l]), Yl = g / mu[l], th = ctanh(g * t[l]); Y = Yl * (Y + Yl * th) / (Yl + Y * th); }
        G[i] = (k - Y) / (k + Y); }
    double complex S = 0; double S0 = 0; double zs[3] = {0.005, 0.010, 0.020}; double complex Hs[3] = {0, 0, 0}; double Hf[3] = {0, 0, 0}; double ca[2] = {0.021, 0.0125}, cb[2] = {0.036, 0.0125}; double complex Mc[2] = {0, 0};
    for (int i = 0; i < n; i++) { double kx = (i + 0.5) * dk;
        for (int j = 0; j < n; j++) { double ky = (j + 0.5) * dk, k = hypot(kx, ky); if (k > kmax) continue;
            double psi = 0; for (int q = 0; q < N; q++) psi += 4 * sin(kx * (W / 2 - q * p)) * sin(ky * (H / 2 - q * p)) / (kx * ky);
            double f = k * psi * psi * exp(-k * k * w * w / 12) / 2; double u = k / dkt; int a = (int)u; double complex g = G[a] + (G[a + 1] - G[a]) * (u - a);
            S += f * g; S0 += f;
            double fw = exp(-k * k * w * w / 24); for (int q = 0; q < 3; q++) { double e = k * psi * exp(-k * zs[q]) / 2 * fw; Hs[q] += e * (1 + g); Hf[q] += e; }
            for (int q = 0; q < 2; q++) Mc[q] += k * psi * exp(-k * 0.010) / 2 * fw * (1 + g) * 4 * sin(kx * ca[q]) * sin(ky * cb[q]) / (kx * ky); } }
    double complex dZ = I * om * mu0 / (4 * M_PI * M_PI) * 4 * dk * dk * S;
    printf("%.5f %.5f %.5f\n", cimag(dZ) / om * 1e6, creal(dZ), mu0 / (4 * M_PI * M_PI) * 4 * dk * dk * S0 * 1e6);   // dL uH, dR ohm, spectral L_free uH
    double hc = 4 * dk * dk / (4 * M_PI * M_PI);
    for (int q = 0; q < 3; q++) printf("%.3f %.3f\n", cabs(Hs[q]) * hc, Hf[q] * hc);   // |Hz| on axis per amp: with stack, free space
    for (int q = 0; q < 2; q++) printf("%.4f\n", cabs(Mc[q]) * hc * mu0 * 1e9);   // mutual to a one-turn card loop 10 mm up, nH: ID-1 (42x72), 25 mm tag
    return 0;
}
