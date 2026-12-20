// Dev only. A key can be up before its trailing mixer write. Keep the press
// number with the pending level, separate from the next press or a UI change.
// All calls run in the input/render loop. No polling or mixer reads.
#pragma once
namespace voltrace {
static unsigned ids[2], serial, sending, pending;
static unsigned id(int btn) { return ids[btn == CINDER_BTN_VOLUP]; }

// evdev normally uses realtime, but a driver can supply monotonic timestamps.
// Reject unrelated clock domains and synthetic events with no timestamp.
static long long age(const ev_event& ev) {
    if (ev.tv_sec == 0 && ev.tv_usec == 0) return -1;
    const long long at = 1000LL * ev.tv_sec + ev.tv_usec / 1000;
    long long delta = now_ms() - at;
    if (delta < 0 || delta > 60000) {
        timespec ts;
        if (clock_gettime(CLOCK_REALTIME, &ts)) return -1;
        delta = 1000LL * ts.tv_sec + ts.tv_nsec / 1000000 - at;
    }
    return delta >= 0 && delta <= 60000 ? delta : -1;
}

static void edge(int btn, const ev_event& ev, bool hold, bool lit, bool early, bool locked) {
    unsigned& n = ids[btn == CINDER_BTN_VOLUP];
    if (ev.value == 1) n = ++serial;
    const long long delay = age(ev);
    char m[164];
    std::snprintf(m, sizeof m,
        "rocker: %u %s key=%s age=%lld hold=%d lit=%d early=%d locked=%d bt=%d", n,
        ev.value == 0 ? "up" : ev.value == 1 ? "down" : "repeat",
        btn == CINDER_BTN_VOLUP ? "+" : "-", delay, hold, lit, early, locked, cinder_get_bt_route());
    clog_(m);
    if (ev.value == 0) n = 0;
}

static void request(int level, bool queued) {
    pending = sending;
    if (!sending) return;
    char m[88];
    std::snprintf(m, sizeof m, "rocker: %u want level=%d queued=%d", sending, level, queued);
    clog_(m);
}

static void written(int level, long long elapsed, const char* via, bool ok) {
    if (!pending) return;
    char m[112];
    std::snprintf(m, sizeof m, "rocker: %u write level=%d cost=%lld via=%s ok=%d",
                  pending, level, elapsed, via, ok);
    clog_(m);
    pending = 0;
}
}
