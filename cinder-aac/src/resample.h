/* resample.h — 44.1 kHz music on a 48 kHz AAC link, and the other way round (#73).
 *
 * Sony asks the headphones to change the link to each song's rate. AirPods refuse, and the PCM then
 * keeps the song's rate while the link and its encoder keep the old one: 44.1 kHz sent as 48 plays
 * 9 % fast. This converts the PCM to the link's rate instead.
 *
 * A windowed-sinc filter, one set of taps for each of the `up` positions an output sample can have
 * between two input samples. 32 taps keep everything below about 18.5 kHz as it was; the AAC encoder
 * stops at 17. State carries over between calls, so the PCM may be cut anywhere. Pure, so the host
 * test can drive it. */
#ifndef RESAMPLE_H
#define RESAMPLE_H

#include <math.h>
#include <stdint.h>
#include <string.h>

enum { RESAMPLE_TAPS = 32, RESAMPLE_MAX_UP = 160 };

typedef struct {
    int up, down;                /* output rate / input rate, in lowest terms; up 0 = off */
    int phase;                   /* how far the next output is past the newest input, in 1/up */
    int at;                      /* where the next input goes in hist */
    uint8_t part[4];             /* a stereo sample cut in two by the end of a call */
    int npart;
    float hist[2][RESAMPLE_TAPS * 2];   /* each input twice, so the filter reads one straight run */
    float taps[RESAMPLE_MAX_UP][RESAMPLE_TAPS];
} resampler;

/* Zeroth-order modified Bessel function, for the Kaiser window. */
static inline double resample_i0(double x)
{
    double sum = 1, term = 1;
    for (int k = 1; k < 40; k++) {
        term *= (x / 2 / k) * (x / 2 / k);
        sum += term;
    }
    return sum;
}

/* Only the pair a song and an AAC link can differ by. Returns 1 when it converts, 0 when it is off
 * (the same rate, or one this does not know). */
static inline int resample_start(resampler* r, int from_hz, int to_hz)
{
    memset(r, 0, sizeof *r);
    if (from_hz == 44100 && to_hz == 48000) { r->up = 160; r->down = 147; }
    else if (from_hz == 48000 && to_hz == 44100) { r->up = 147; r->down = 160; }
    else return 0;
    const double pi = 3.14159265358979323846, beta = 8.0;   /* about 80 dB down outside the band */
    /* The cut sits at half the lower of the two rates. */
    const double cut = to_hz < from_hz ? (double)to_hz / from_hz : 1.0;
    for (int p = 0; p < r->up; p++) {
        double sum = 0, t[RESAMPLE_TAPS];
        for (int i = 0; i < RESAMPLE_TAPS; i++) {
            /* The oldest input is tap 0; the output lies p/up past the middle of the run. */
            const double x = i - (RESAMPLE_TAPS / 2 - 1) - (double)p / r->up;
            const double w = x / (RESAMPLE_TAPS / 2);
            const double s = x == 0 ? 1 : sin(pi * cut * x) / (pi * cut * x);
            t[i] = w * w >= 1 ? 0 : s * resample_i0(beta * sqrt(1 - w * w));
            sum += t[i];
        }
        for (int i = 0; i < RESAMPLE_TAPS; i++) r->taps[p][i] = (float)(t[i] / sum);
    }
    return 1;
}

/* The most stereo samples `bytes` of input can give. */
static inline unsigned resample_room(unsigned bytes) { return bytes / 4 * 160 / 147 + 3; }

/* Converts `len` bytes of 16-bit stereo; `out` holds resample_room(len) stereo samples. Returns how
 * many it wrote. */
static inline unsigned resample_run(resampler* r, const uint8_t* in, unsigned len, int16_t* out)
{
    unsigned n = 0;
    while (len--) {
        r->part[r->npart++] = *in++;
        if (r->npart < 4) continue;
        r->npart = 0;
        int16_t s[2];
        memcpy(s, r->part, 4);
        for (int c = 0; c < 2; c++) r->hist[c][r->at] = r->hist[c][r->at + RESAMPLE_TAPS] = s[c];
        r->at = (r->at + 1) % RESAMPLE_TAPS;
        for (; r->phase < r->up; r->phase += r->down, n++) {
            const float* t = r->taps[r->phase];
            for (int c = 0; c < 2; c++) {
                const float* h = r->hist[c] + r->at;   /* oldest first */
                float v = 0;
                for (int i = 0; i < RESAMPLE_TAPS; i++) v += h[i] * t[i];
                out[n * 2 + c] = (int16_t)(v >= 32767 ? 32767 : v <= -32768 ? -32768 : lrintf(v));
            }
        }
        r->phase -= r->up;
    }
    return n;
}

#endif
