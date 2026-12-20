// The DAC/amp's standby switch, written off the render thread. Host-tested: tools/codec_standby_selftest.cpp.
//
// Both directions go through the driver's global mutex (cxd3778gf_put_standby), and both froze the screen
// when written from the render loop: out of standby is ~0.7 s of I2C writes and settle delays (11-22,
// `stall: housekeeping 746 ms`), into it ~0.3 s (12-20: 285–298 ms at every `codec: idle 30 s` that was
// timed). Into standby happens with the screen lit too, whenever the codec is out of the path (Bluetooth).
//
// One write at a time. The idle tick decides when to sleep and owns its own `we_slept`; the answer of a
// standby comes back to it through take_slept(), so it never believes a standby that has not landed.
#pragma once
#include <atomic>
#include <cstdio>
#include <ctime>
#include <pthread.h>

struct CodecStandby {
    int (*write)(int on);           // cinder_codec_set_standby; 0 = done
    void (*say)(const char* line);  // the log

    CodecStandby(int (*w)(int), void (*s)(const char*)) : write(w), say(s) {}

    // A write is running. fm_radio.h waits for it before it reads the jack type through the same driver.
    bool busy() const { return busy_.load(); }

    // Ask for standby (on=1) or wake (on=0). False while another write runs: the idle tick asks again a
    // second later, and a wake that lost to a standby is made when that standby's answer comes back.
    bool start(int on) {
        bool idle = false;
        if (!busy_.compare_exchange_strong(idle, true)) return false;
        on_ = on;
        pthread_attr_t at;
        pthread_attr_init(&at);
        pthread_attr_setdetachstate(&at, PTHREAD_CREATE_DETACHED);
        pthread_t th;
        if (pthread_create(&th, &at, run, this) != 0) run(this);   // no thread: pay the freeze, still switch
        pthread_attr_destroy(&at);
        return true;
    }

    // What became of the last standby: 1 it took, -1 the driver refused, 0 nothing new. Clears it.
    int take_slept() { return slept_.exchange(0); }

private:
    std::atomic<bool> busy_{false};
    std::atomic<int> slept_{0};
    int on_ = 0;

    static long long ms() {
        timespec t;
        clock_gettime(CLOCK_MONOTONIC, &t);
        return (long long)t.tv_sec * 1000 + t.tv_nsec / 1000000;
    }
    static void* run(void* p) {
        auto* c = static_cast<CodecStandby*>(p);
        const int on = c->on_;
        const long long t0 = ms();
        const int rc = c->write(on);
        char m[64];
        std::snprintf(m, sizeof m, on ? "codec: standby took %lld ms" : "codec: awake from standby in %lld ms",
                      ms() - t0);
        c->say(m);
        // Answer first, then free: a tick that sees it free has the answer, so it never asks for a
        // second standby on top of one that has already landed.
        if (on) c->slept_.store(rc == 0 ? 1 : -1);
        c->busy_.store(false);
        return nullptr;
    }
};
