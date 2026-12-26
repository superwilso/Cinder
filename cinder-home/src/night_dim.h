/* night_dim.h — the backlight below Sony's floor, for cinder-power's verbs night1..night5 and day1.
 * Host-tested: tools/nightdim_selftest.cpp.
 *
 * Sony's display driver never gives the backlight less than about 100 of 1024 (ddp_bls.c, lcd_pwm_min),
 * so the lowest brightness node value still lights a dark room. The duty itself sits in one display
 * register, and the driver writes it only when the brightness changes, on the next frame. The panel is
 * steady down to 4 (owner, 2026-12-26). The register is reached through the display driver's own debug
 * file; the LED's `duty` node panics this kernel and is never touched.
 *
 * The driver's own write lands some time after the node's, so one write here could come before it and be
 * undone. This holds for half a second instead: whenever the register shows Sony's floor, the step's
 * duty goes in. Any other value is somebody else's and is left alone. */
#pragma once
#include <fcntl.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

enum { ND_FLOOR_LO = 100, ND_FLOOR_HI = 110, ND_ROUNDS = 24 };
/* Night's five brightness steps, the last being Sony's floor itself, then day's first: Sony's lowest two
 * day levels, 103 and 110, look the same (owner, 2026-12-26). */
enum { ND_STEPS = 6, ND_DAY1 = 6 };
static const int kDimDuty[ND_STEPS] = { 4, 8, 20, 45, 101, 60 };
enum { ND_OK = 0, ND_REFUSED = 6, ND_NOT_LOW = 7 };

struct nd_io {
    int  (*lit)(void);      /* 1: the backlight node is at its lowest level, 1 */
    int  (*get)(void);      /* the duty, or -1: no debug file */
    void (*set)(int duty);
    void (*nap)(int ms);
};

/* "regr: 0xF400A0A0 = 0x00000065" -> 101, or -1. */
static int nd_parse(const char *s)
{
    const char *eq = strstr(s, "= 0x");
    return strstr(s, "0xF400A0A0") && eq ? (int)strtol(eq + 2, 0, 16) : -1;
}

static int nd_ours(int d)
{
    for (int i = 0; i < ND_STEPS; i++) if (kDimDuty[i] == d) return 1;
    return d >= ND_FLOOR_LO && d <= ND_FLOOR_HI;
}

static int night_dim(const struct nd_io *io, int step)
{
    const int duty = kDimDuty[step - 1];
    int now = -1;
    for (int i = 0; i < ND_ROUNDS; i++) {
        if (!io->lit()) return ND_NOT_LOW;      /* a brighter level, or off: not ours any more */
        now = io->get();
        if (now < 0) return ND_REFUSED;
        if (now != duty && nd_ours(now)) {
            io->set(duty);
            now = io->get();
        }
        io->nap(i < 12 ? 8 : 35);                 /* quick at first: Sony's level shows until we write */
    }
    return now == duty ? ND_OK : ND_REFUSED;
}

#define ND_DBG "/sys/kernel/debug/dispsys"

static int nd_file_lit(void)
{
    char b[8] = {0};
    int fd = open("/sys/class/leds/lcd-backlight/brightness", O_RDONLY);
    if (fd < 0) return 0;
    const ssize_t n = read(fd, b, sizeof b - 1);
    close(fd);
    return n > 0 && atoi(b) == 1;
}

static int nd_file_ask(const char *cmd, char *out, size_t cap)
{
    int fd = open(ND_DBG, O_RDWR);
    if (fd < 0) return -1;
    ssize_t n = write(fd, cmd, strlen(cmd));
    if (n > 0) n = pread(fd, out, cap - 1, 0);
    close(fd);
    if (n <= 0) return -1;
    out[n] = 0;
    return 0;
}

static int nd_file_get(void)
{
    char b[96];
    return nd_file_ask("regr:F400A0A0", b, sizeof b) == 0 ? nd_parse(b) : -1;
}

static void nd_file_set(int duty)
{
    /* 3 = write straight through, 0 = as it was: what the driver does around its own write. */
    static const char hex[] = "0123456789ABCDEF";
    char cmd[] = "regw:F400A0B0,3 regw:F400A0A0,00 regw:F400A0B0,0", b[256];
    char *v = strstr(cmd, ",00");
    v[1] = hex[duty >> 4 & 15];
    v[2] = hex[duty & 15];
    nd_file_ask(cmd, b, sizeof b);
}

static void nd_file_nap(int ms) { usleep((useconds_t)ms * 1000); }

/* The display block has no clock while the screen sleeps, and reading its registers then can hang the
 * bus. This read returns once the screen is up, at once when it already is. */
static int nd_screen_up(void)
{
    char b[16];
    int fd = open("/sys/power/wait_for_fb_wake", O_RDONLY);
    if (fd < 0) return 0;
    const ssize_t n = read(fd, b, sizeof b);
    close(fd);
    return n > 0;
}

static int night_dim_verb(int step)
{
    static const struct nd_io io = { nd_file_lit, nd_file_get, nd_file_set, nd_file_nap };
    return nd_screen_up() ? night_dim(&io, step) : ND_REFUSED;
}
