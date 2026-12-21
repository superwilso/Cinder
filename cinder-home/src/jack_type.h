// The plug type ("jack status se": none, 3-pin, 5-pin NC…), read off the render thread.
// Host-tested: tools/jack_type_selftest.cpp.
//
// The read waits for the driver's global mutex. When a plug goes in or out the driver reports it first and
// then keeps that mutex while it sets the tone, volume and mute for the new plug
// (cxd3778gf_check_jack_status_se), so asking right after the report waited for all of it: 727 ms with the
// screen lit (12-21). The same after a wake from standby (11-22, 901 ms).
#pragma once
#include <atomic>
#include <pthread.h>

struct JackType {
    int (*read)();   // cinder_codec_get_jack_se

    explicit JackType(int (*r)()) : read(r) {}

    int type() const { return type_.load(); }   // the last answer, -1 before the first
    bool busy() const { return busy_.load(); }

    // Read it again. False while a read is still waiting for the driver.
    bool ask() {
        bool idle = false;
        if (!busy_.compare_exchange_strong(idle, true)) return false;
        pthread_attr_t at;
        pthread_attr_init(&at);
        pthread_attr_setdetachstate(&at, PTHREAD_CREATE_DETACHED);
        pthread_t th;
        if (pthread_create(&th, &at, run, this) != 0) run(this);   // no thread: pay the wait, still read
        pthread_attr_destroy(&at);
        return true;
    }

private:
    std::atomic<int> type_{-1};
    std::atomic<bool> busy_{false};

    static void* run(void* p) {
        auto* j = static_cast<JackType*>(p);
        j->type_.store(j->read());
        j->busy_.store(false);
        return nullptr;
    }
};
