/* Host test for resample.h: cc -O2 -Wall -o /tmp/resample_test test/resample_test.c -lm && /tmp/resample_test */
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>

#include "../src/resample.h"

static const double PI = 3.14159265358979323846;
enum { SECS = 2 };

/* Converts SECS of a tone (left; right is silent) in pieces of `chunk` bytes. Returns the stereo
 * samples written. */
static unsigned tone(int from, int to, double hz, unsigned chunk, int16_t** out)
{
    static resampler r;
    const unsigned frames = (unsigned)from * SECS, bytes = frames * 4;
    int16_t* in = calloc(frames, 4);
    *out = calloc(resample_room(bytes) + 8, 4);
    for (unsigned i = 0; i < frames; i++) in[i * 2] = (int16_t)lrint(16000 * sin(2 * PI * hz * i / from));
    assert(resample_start(&r, from, to));
    unsigned n = 0;
    for (unsigned at = 0; at < bytes; at += chunk) {
        const unsigned len = bytes - at < chunk ? bytes - at : chunk;
        const unsigned got = resample_run(&r, (uint8_t*)in + at, len, *out + n * 2);
        assert(got <= resample_room(len));
        n += got;
    }
    free(in);
    return n;
}

/* The tone's level at `hz` in the output, and everything else there, both against 16000 (dB). */
static void measure(const int16_t* o, unsigned n, int rate, double hz, double* level, double* rest)
{
    double a = 0, b = 0, all = 0;
    const unsigned skip = 1000, m = (unsigned)rate;   /* one whole second: whole cycles of any Hz */
    assert(n >= skip + m);
    for (unsigned i = 0; i < m; i++) {
        const double v = o[(skip + i) * 2], w = 2 * PI * hz * i / rate;
        a += v * cos(w); b += v * sin(w); all += v * v;
    }
    const double p = 2 * (a * a + b * b) / m / m;
    *level = 10 * log10(p / (16000.0 * 16000 / 2) + 1e-12);
    *rest = 10 * log10(fabs(all / m - p) / (16000.0 * 16000 / 2) + 1e-12);
}

int main(void)
{
    static resampler r;
    assert(!resample_start(&r, 44100, 44100) && r.up == 0);
    assert(!resample_start(&r, 96000, 48000) && r.up == 0);

    const int pair[2][2] = {{44100, 48000}, {48000, 44100}};
    for (int k = 0; k < 2; k++) {
        const int from = pair[k][0], to = pair[k][1];
        const double hz[] = {50, 1000, 10000, 17000};
        for (int i = 0; i < 4; i++) {
            int16_t* o;
            const unsigned n = tone(from, to, hz[i], 8192, &o);
            /* As long as it was: this is the speed. */
            assert(abs((int)n - to * SECS) <= 1);
            double level, rest;
            measure(o, n, to, hz[i], &level, &rest);
            printf("%d -> %d, %5.0f Hz: level %+.2f dB, everything else %.0f dB\n", from, to, hz[i], level, rest);
            assert(fabs(level) < 0.1 && rest < -70);
            for (unsigned j = 0; j < n; j++) assert(o[j * 2 + 1] == 0);   /* the channels stay apart */
            free(o);
        }
        /* Cut anywhere, also inside a sample, it gives the same. */
        int16_t *whole, *cut;
        const unsigned n = tone(from, to, 997, 8192, &whole);
        assert(tone(from, to, 997, 1021, &cut) == n && memcmp(whole, cut, n * 4) == 0);
        free(whole); free(cut);
    }

    /* Full-scale square waves overshoot the filter: held at the limit, never wrapped round. */
    int16_t in[2000], out[2400];
    for (int i = 0; i < 1000; i++) in[i * 2] = in[i * 2 + 1] = i / 25 % 2 ? 32767 : -32768;
    assert(resample_start(&r, 44100, 48000));
    const unsigned n = resample_run(&r, (uint8_t*)in, sizeof in, out);
    int flips = 0;   /* from 40 on: the start, out of silence, ripples round zero */
    for (unsigned i = 40; i < n; i++) flips += (out[i * 2] > 0) != (out[i * 2 - 2] > 0);
    assert(flips >= 37 && flips <= 39);

    puts("resample: ok");
    return 0;
}
