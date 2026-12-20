// The trace must attribute a late write to the released key, even across a
// new press, and ignore writes initiated by the screen or a route change.
#include <cassert>
#include <cstdio>
#include <ctime>
#include <string>

struct ev_event { long tv_sec, tv_usec; int value; };
enum { CINDER_BTN_VOLUP = 9, CINDER_BTN_VOLDOWN = 10 };
static std::string line;
static void clog_(const char* text) { line = text; }
static long long now_ms() { return 10040; }
static int cinder_get_bt_route() { return 0; }

#include "../src/volume_trace.h"

int main() {
    using namespace voltrace;
    assert(age({0, 0, 1}) == -1);
    edge(CINDER_BTN_VOLUP, {10, 0, 1}, true, false, true, false);
    assert(line.find("down key=+ age=40 hold=1 lit=0 early=1 locked=0 bt=0") != std::string::npos);
    sending = id(CINDER_BTN_VOLUP);
    request(41, false);
    written(41, 1, "ioctl", true);
    assert(line.find("write level=41 cost=1 via=ioctl ok=1") != std::string::npos);
    edge(CINDER_BTN_VOLUP, {10, 10000, 2}, true, false, true, false);
    assert(sending == id(CINDER_BTN_VOLUP));
    request(42, true);
    const auto original = sending;
    sending = 0;
    edge(CINDER_BTN_VOLUP, {10, 20000, 0}, true, false, true, false);
    edge(CINDER_BTN_VOLDOWN, {10, 30000, 1}, true, false, true, false);
    assert(id(CINDER_BTN_VOLDOWN) != original);
    written(42, 5, "amixer", false);
    assert(line == "rocker: " + std::to_string(original) + " write level=42 cost=5 via=amixer ok=0");
    line.clear();
    request(43, false);
    written(43, 1, "ioctl", true);
    assert(line.empty());
}
