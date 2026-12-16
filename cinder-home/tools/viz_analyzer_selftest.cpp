// Exercise the real housekeeping tick with a player that can stay busy across
// several frames and a fake analyzer whose IPC costs are known.
#include <cassert>
#include <cstdio>
#include <string>
#include "cinder_analyzer.h"

#define CINDER_DEV 1
#define CINDER_APP5 1
namespace worker {
bool pending;
bool busy() { return pending; }
}
static bool g_screen_on = true, wanted, running, fail_start;
static int hz = 20, window_ms, starts, stops;
static unsigned last_window;
static float last_hz;
static long long clock_ms;
static std::string log_line;
long long now_ms() { return clock_ms; }
void clog_(const char* m) { log_line = m; }
void run_guarded(const char*, unsigned, void (*f)()) { f(); }
bool viz_analyzer_enabled() { return true; }
int cinder_viz_wants_analyzer() { return wanted; }
int cinder_viz_analyzer_rate_hz() { return hz; }
int cinder_viz_analyzer_window_ms() { return window_ms; }
int cinder_analyzer_is_running() { return running; }
int cinder_analyzer_start(int mode, float rate, unsigned samples) {
    assert(!running && mode == CINDER_ANALYZER_SPECTRUM);
    ++starts;
    clock_ms += 36;
    last_hz = rate;
    last_window = samples;
    running = !fail_start;
    return running ? 0 : -1;
}
void cinder_analyzer_stop() {
    assert(running);
    ++stops;
    clock_ms += 156;
    running = false;
}

#include "../src/viz_analyzer.h"

int main() {
    // The tap recovers before Next finishes. No stale start on completion.
    worker::pending = wanted = true;
    viz_analyzer_tick();
    worker::pending = wanted = false;
    viz_analyzer_tick();
    assert(starts == 0 && stops == 0);

    // A lasting miss starts the fallback once idle. A failed start is retried.
    worker::pending = wanted = fail_start = true;
    viz_analyzer_tick();
    assert(starts == 0);
    worker::pending = false;
    viz_analyzer_tick();
    assert(!running && starts == 1);
    fail_start = false;
    viz_analyzer_tick();
    viz_analyzer_tick();
    assert(running && starts == 2 && last_hz == 20 && last_window == 0);

    // While busy the tap recovers then goes stale again. Keep streaming.
    worker::pending = true;
    wanted = false;
    viz_analyzer_tick();
    wanted = true;
    hz = 30;
    viz_analyzer_tick();
    assert(stops == 0 && starts == 2);
    window_ms = 100;
    worker::pending = false;
    viz_analyzer_tick();
    assert(stops == 1 && starts == 3 && last_hz == 30 && last_window == 4410);
    assert(log_line.find("stop=156 start=36") != std::string::npos);

    // Screen off always stops, even during a skip.
    worker::pending = true;
    g_screen_on = false;
    viz_analyzer_tick();
    assert(!running && stops == 2);
    worker::pending = false;
    viz_analyzer_tick();
    assert(starts == 3);

    // A sustained tap recovery while busy must stop once the player is free.
    g_screen_on = true;
    viz_analyzer_tick();
    worker::pending = true;
    wanted = false;
    viz_analyzer_tick();
    assert(running);
    worker::pending = false;
    viz_analyzer_tick();
    assert(!running && stops == 3);
}
