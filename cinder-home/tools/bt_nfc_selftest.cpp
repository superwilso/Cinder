// bt_nfc_selftest — host test for NFC tap-to-pair (src/bt_nfc.cpp): a reader that will not start is
// tried ten times, two seconds apart, and a tap that lands during a pairing is handed over without
// losing the address that pairing is waiting to connect. The real file, against a fake NfcService
// client; what shell.h lends it is defined here.
#include "../src/bt_nfc.cpp"

#include <atomic>
#include <cstring>
#include <new>
#include <sched.h>

static volatile long long t_now = 100000;
static int bt_on = 1, off_lines = 0;
bool g_screen_on = true, g_house_due = false;
long long now_ms() { return t_now; }
void clog_(const char* m) { if (std::strstr(m, "off for this session")) off_lines++; }
int run_guarded(const char*, unsigned, void (*fn)()) { fn(); return 0; }
extern "C" int cinder_get_bt_on(void) { return bt_on; }

static int fails = 0;
static void check(bool ok, const char* what) {
    std::printf("%s  %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok) fails++;
}

// The fake client: a vtable whose Start refuses, and remembers when it was asked.
static std::vector<long long> starts;
static int ok0(void*) { return 0; }
static int refuse(void*, const unsigned*) { starts.push_back((long long)t_now); return 1; }
// Open takes 0.75 s on the player: here it returns only once the frame that asked has ended.
static std::atomic<bool> may_open{false};
static int open_later(void*) { while (!may_open) sched_yield(); return 0; }
static void* vt[12];
static void* fake_client = vt;

static void frames(int ms) {   // the render loop, 16 ms a frame
    for (int i = 0; i < ms / 16; i++) {
        t_now = t_now + 16;
        may_open = false;
        nfc_tick();
        may_open = true;
        while (g_nfc_open == 1) sched_yield();
    }
}

static void tap(unsigned char last, const char* name) {   // the looper's side, as Sony lays it out
    alignas(8) static unsigned char oob[0x80];
    auto* a = new (oob) std::vector<unsigned char>(6, last);
    auto* n = new (oob + 0x1c) std::string(name);
    g_nfc_listener.OnBluetoothOob(oob);
    n->~basic_string();
    a->~vector();
}

int main() {
    for (void*& slot : vt) slot = (void*)&ok0;
    vt[VIDX_NfcOpen] = (void*)&open_later;
    vt[VIDX_NfcStart] = (void*)&refuse;
    g_nfc_client = &fake_client;

    frames(60000);
    check(starts.size() == 10, "a reader that will not start is tried ten times");
    bool paced = true;
    for (size_t i = 1; i < starts.size(); i++) {
        const long long gap = starts[i] - starts[i - 1];
        if (gap < 2000 || gap > 2100) paced = false;
    }
    check(paced, "...two seconds apart");
    check(off_lines == 1, "...and says once that it has given up");
    bt_on = 0; frames(16); bt_on = 1; frames(100);
    check(starts.size() == 11, "a radio toggle earns the tries again");

    std::vector<unsigned char> addr;
    std::string name;
    const std::vector<unsigned char> first(6, 1), second(6, 2);
    tap(1, "A");
    check(nfc_tapped() && !nfc_tapped(), "a tap is reported once");
    check(g_house_due, "...and brings the housekeeping forward");
    nfc_take_tap(addr, name);
    nfc_set_connect_after_pair(addr);   // as the dispatch does for headphones it has to pair

    tap(2, "B");                        // while that pairing is still going
    check(nfc_connect_after_pair() == first, "the looper leaves the pending connect alone");
    addr.clear();
    name.clear();
    check(nfc_tapped(), "the second tap is reported");
    nfc_take_tap(addr, name);
    check(addr == second && name == "B", "...and hands over its own address and name");
    addr.clear();
    nfc_take_tap(addr, name);
    check(addr.empty(), "...once");

    return fails ? 1 : 0;
}
