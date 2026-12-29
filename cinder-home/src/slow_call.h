// slow_call.h — dev builds: name whatever held the render thread, in the log line above its
// `stall: loop pass`. A pass only says how long the screen stood still; two freezes over a second
// (12-21: 1.7 s switching Bluetooth off as Wi-Fi went off, 1.2 s entering the receiver) had no
// other line saying which call it was. Read with `tools/devctl.sh stalls`.
#pragma once

#include <sys/resource.h>

#ifdef CINDER_DEV
extern bool g_screen_on;   // panel lit? (defined with the screen state, further down main.cpp)
struct SlowCall {
    const char* const what;
    const long long t0 = now_ms();
    explicit SlowCall(const char* w) : what(w) {}
    ~SlowCall() {
        const long long ms = now_ms() - t0;
        if (ms < 50 || !g_screen_on) return;   // 50: the same floor as `stall: loop pass`
        char m[128];
        std::snprintf(m, sizeof m, "stall: call '%s' %lld ms", what, ms);
        clog_(m);
    }
};

// Where a slow pass of the frame loop spent its time: LOOP_MARK() closes a stretch, and the
// `stall: loop pass` line names the source line the slowest one ends on, with this thread's own CPU
// time over the pass (user + kernel: near zero means it waited, near the whole pass means it span).
struct LoopTimer {
    long long mark = 0, worst = 0, cpu_user = 0, cpu_sys = 0, rested = 0;
    int line = 0;
    static void cpu(long long* user, long long* sys) {
        struct rusage r;
        getrusage(RUSAGE_THREAD, &r);
        *user = r.ru_utime.tv_sec * 1000LL + r.ru_utime.tv_usec / 1000;
        *sys  = r.ru_stime.tv_sec * 1000LL + r.ru_stime.tv_usec / 1000;
    }
    void start(long long now) { mark = now; worst = 0; line = 0; rested = 0; cpu(&cpu_user, &cpu_sys); }
    // The loop's own sleep is not a stall: `slept` of the `planned` it asked for is left out of the
    // pass and of its stretches. Counted, every 50 ms rest of a lit, still screen was "slow", ten
    // lines a second into the log (player, 12-28). Sleeping past `planned` still counts.
    void rest(long long slept, long long planned) {
        const long long r = slept < planned ? slept : planned;
        mark += r;
        rested += r;
    }
    long long busy(long long pass) const { return pass - rested; }
    void close(int at) {
        const long long t = now_ms();
        if (t - mark > worst) { worst = t - mark; line = at; }
        mark = t;
    }
    void say(long long pass) const {
        long long u, k;
        cpu(&u, &k);
        char m[144];
        std::snprintf(m, sizeof m, "stall: loop pass %lld ms (worst %lld ms, ending at main.cpp:%d, cpu %lld+%lld ms)",
                      pass, worst, line, u - cpu_user, k - cpu_sys);
        clog_(m);
    }
};
static LoopTimer g_loop_timer;
#define LOOP_MARK() g_loop_timer.close(__LINE__)
#else
struct SlowCall { explicit SlowCall(const char*) {} };
#define LOOP_MARK() do {} while (0)
#endif
