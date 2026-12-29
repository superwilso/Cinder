// slowcall_selftest — host test for the dev build's stall watcher (src/slow_call.h).
//
// The defect it pins: the loop rests 50 ms on a lit, still screen (frame_budget.h), and the watcher
// counted the rest, so it wrote "stall: loop pass 51 ms" up to ten times a second to /contents.
#define CINDER_DEV 1
#include <cstdio>
#include <time.h>

static long long g_now = 0;
static long long now_ms() { return g_now; }
static void clog_(const char*) {}
bool g_screen_on = true;
#include "../src/slow_call.h"

static int fails = 0;
static void check_eq(long long got, long long want, const char* what) {
    std::printf("  %-4s %s (got %lld, want %lld)\n", got == want ? "ok" : "FAIL", what, got, want);
    if (got != want) fails = 1;
}

// One pass as render_driver runs it: `work` ms, then a sleep of `planned` that took `slept`.
static long long pass(long long work, long long planned, long long slept) {
    const long long t0 = g_now;
    g_loop_timer.start(t0);
    g_now += work;
    g_loop_timer.close(1);
    g_now += slept;
    g_loop_timer.rest(slept, planned);
    g_loop_timer.close(2);   // the stretch that ends at the next pass's top: the sleep
    return g_loop_timer.busy(g_now - t0);
}

int main() {
    check_eq(pass(1, 49, 50), 2, "a 50 ms rest is not a stall (1 ms late counts)");
    check_eq(g_loop_timer.worst, 1, "…and the sleep is not named as the slowest stretch");
    check_eq(pass(1, 49, 8), 1, "woken early by a touch: only what it slept is left out");
    check_eq(pass(80, 1, 1), 80, "work that held the screen still counts in full");
    check_eq(g_loop_timer.line, 1, "…and names the line it ended on");
    check_eq(pass(1, 49, 400), 352, "a sleep that overran by 350 ms is a stall");

    std::printf(fails ? "SLOWCALL SELFTEST FAILED\n" : "PASS — the stall watcher leaves the loop's own rest out\n");
    return fails;
}
