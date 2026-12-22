// A sound driver value (the plug type, the volume), read off the render thread.
// Host-tested: tools/driver_read_selftest.cpp.
//
// The read waits for the driver's global mutex. When a plug goes in or out the driver reports it first and
// then keeps that mutex while it sets the tone, volume and mute for the new plug
// (cxd3778gf_check_jack_status_se), so asking right after the report waited for all of it: 727 ms with the
// screen lit (12-21). The same after a wake from standby (11-22, 901 ms) or from sleep (12-22, 870 ms).
#pragma once
#include <atomic>
#include <pthread.h>

struct DriverRead {
    int (*read)();

    explicit DriverRead(int (*r)()) : read(r) {}

    int last() const { return last_.load(); }   // the last answer, -1 before the first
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
    std::atomic<int> last_{-1};
    std::atomic<bool> busy_{false};

    static void* run(void* p) {
        auto* j = static_cast<DriverRead*>(p);
        j->last_.store(j->read());
        j->busy_.store(false);
        return nullptr;
    }
};
