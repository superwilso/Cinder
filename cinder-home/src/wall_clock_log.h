// The time of day, in the log now and then. The log's own seconds count from the app's start and stop
// while the player sleeps, so "it stuttered at 14:20" could not be found in it (12-20).
// tools/daylog.py reads the `clock:` lines. Tested by tools/wall_clock_log_selftest.cpp.
#pragma once
#include <cstdio>
#include <ctime>

// Due every ten minutes, and when the two clocks have moved apart: the player slept, or its time was set.
struct WallClockLog {
    static constexpr long long EVERY_S = 600, APART_S = 2;
    long long wall = 0, mono = 0;   // at the last line; wall 0 = none yet

    bool due(long long wall_s, long long mono_s) {
        const long long apart = (wall_s - wall) - (mono_s - mono);
        if (wall && mono_s - mono < EVERY_S && apart <= APART_S && apart >= -APART_S) return false;
        wall = wall_s;
        mono = mono_s;
        return true;
    }
};

// The line to log now, or NULL. Called from the once-a-second housekeeping, so it wakes nothing.
static inline const char* wall_clock_line(time_t wall_s, long long mono_s) {
    static WallClockLog last;
    static char m[48];
    if (!last.due((long long)wall_s, mono_s)) return nullptr;
    struct tm t;
    localtime_r(&wall_s, &t);
    std::strftime(m, sizeof m, "clock: %Y-%m-%d %H:%M:%S", &t);
    return m;
}
