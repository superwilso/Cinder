// A slow switch written off the render thread, where only the last request matters (the touch panel).
// Host-tested: tools/latest_write_selftest.cpp.
//
// Waking the touch controller is two 50 ms waits in its driver (himax_hx8526_ts_sleep_out), and the first
// lit frame waited behind them: 120 ms on every Power press (12-22). Power twice quickly asks for the
// opposite while the first is still running, so the thread goes round again until it has written the last one.
#pragma once
#include <atomic>
#include <pthread.h>

struct LatestWrite {
    void (*write)(int);

    explicit LatestWrite(void (*w)(int)) : write(w) {}

    bool busy() const { return busy_.load(); }

    void ask(int v) {
        want_.store(v);
        if (busy_.exchange(true)) return;   // the running thread sees it
        pthread_attr_t at;
        pthread_attr_init(&at);
        pthread_attr_setdetachstate(&at, PTHREAD_CREATE_DETACHED);
        pthread_t th;
        if (pthread_create(&th, &at, run, this) != 0) run(this);   // no thread: pay the wait, still write
        pthread_attr_destroy(&at);
    }

private:
    std::atomic<int> want_{0};
    std::atomic<bool> busy_{false};

    static void* run(void* p) {
        auto* s = static_cast<LatestWrite*>(p);
        int v;
        do {
            v = s->want_.load();
            s->write(v);
            s->busy_.store(false);
            // A request made while this wrote found it busy and left: take it, unless its caller came
            // after the line above and started a thread of its own.
        } while (s->want_.load() != v && !s->busy_.exchange(true));
        return nullptr;
    }
};
