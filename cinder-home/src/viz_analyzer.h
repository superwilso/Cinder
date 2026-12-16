// Start/stop Sony's spectrum analyzer to match what the screen is actually showing.
//
// Included from main.cpp and the host test. Cinder uses the decoded samples when
// they are fresh. If they dry up, the screen can request Sony's analyzer instead.
// Start and stop both call Sony synchronously, so both need their own guard.
#pragma once

// The service reads both settings on start. Changing either needs a restart.
// The guard takes a bare function pointer, so pass arguments through file scope.
// Only the display thread writes them and runs the guarded calls.
float    g_an_rate_hz = 20.0f;
unsigned g_an_window  = 0;

void viz_analyzer_tick() {
#if defined(CINDER_DEV) && defined(CINDER_APP5)
    const long long entered = now_ms();
#endif
    const bool want = g_screen_on && viz_analyzer_enabled() && cinder_viz_wants_analyzer();
    const bool running = cinder_analyzer_is_running() != 0;

    if (!want && !running) return;

#if defined(CINDER_DEV) && defined(CINDER_APP5)
    // A skip interrupts the supply of samples. Starting a fallback or stopping
    // one while the player is still changing songs can block the display thread.
    // Re-evaluate on the next tick (player_worker_tick requests one on completion).
    // Never queue an old request. A dark screen still shuts the stream down now.
    const bool busy = worker::busy();
    if (busy && g_screen_on) {
        if (want != running)
            clog_(want ? "viz: player busy, defer start" : "viz: player busy, defer stop");
        return;
    }
#endif

    // The window arrives in MILLISECONDS because only this side knows a sample rate. 44100 is the
    // rate this player is overwhelmingly fed; being one step out on a 48k track costs a few
    // percent of an averaging window, which is not something an eye can see on a bar display.
    static const unsigned kAssumedRate = 44100;
    const int   rate_hz   = want ? cinder_viz_analyzer_rate_hz() : 0;
    const int   window_ms = want ? cinder_viz_analyzer_window_ms() : 0;
    const unsigned window_samples =
        window_ms > 0 ? static_cast<unsigned>(window_ms) * kAssumedRate / 1000u : 0u;
    static int      s_rate = 0;
    static unsigned s_window = 0;
    if (want && running && rate_hz == s_rate && window_samples == s_window) return;

#if defined(CINDER_DEV) && defined(CINDER_APP5)
    // run_guarded prints each label only once. Time later transitions too.
    const long long before = now_ms();
#endif
    if (running) {
        // Keep the guards separate so a hang in Stop is attributed to Stop.
        run_guarded(want ? "viz: analyzer restart (settings)" : "viz: analyzer stop",
                    6, []() { cinder_analyzer_stop(); });
    }
#if defined(CINDER_DEV) && defined(CINDER_APP5)
    const long long stopped = running ? now_ms() : before;
#endif
    if (want) {
        g_an_rate_hz = static_cast<float>(rate_hz);
        g_an_window  = window_samples;
        run_guarded("viz: analyzer start", 10, []() {
            cinder_analyzer_start(CINDER_ANALYZER_SPECTRUM, g_an_rate_hz, g_an_window);
        });
        s_rate = rate_hz;
        s_window = window_samples;
    }
#if defined(CINDER_DEV) && defined(CINDER_APP5)
    const long long end = want ? now_ms() : stopped;
    if (end - entered > 3) {   // same threshold as the housekeeping report
        char m[144];
        std::snprintf(m, sizeof m, "stall: viz %s poll=%lld stop=%lld start=%lld ms busy=%d",
                      !want ? "stop" : running ? "restart" : "start",
                      before - entered, stopped - before, end - stopped, busy);
        clog_(m);
    }
#endif
}
