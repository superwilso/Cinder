// The codec's standby off the render thread (src/codec_standby.h).
#include "../src/codec_standby.h"
#include <cassert>
#include <cstring>
#include <unistd.h>

static std::atomic<int> g_rc{0}, g_writes{0}, g_last{-1};
static std::atomic<bool> g_hold{false};
static char g_said[64];

static int fake_write(int on) {
    while (g_hold.load()) usleep(1000);   // the driver's mutex, held as long as the test likes
    g_last.store(on);
    g_writes.fetch_add(1);
    return g_rc.load();
}
static void fake_say(const char* m) { std::snprintf(g_said, sizeof g_said, "%s", m); }

static void settle(CodecStandby& c) {
    for (int i = 0; i < 2000 && c.busy(); i++) usleep(1000);
    assert(!c.busy());
}

int main() {
    CodecStandby c{fake_write, fake_say};
    assert(c.take_slept() == 0);

    // A standby: the caller is back at once, the answer arrives with the write.
    g_hold = true;
    assert(c.start(1));
    assert(c.busy());
    assert(!c.start(0) && !c.start(1));   // one write at a time
    assert(c.take_slept() == 0);          // not landed: nobody may think it is asleep
    g_hold = false;
    settle(c);
    assert(g_writes == 1 && g_last == 1);
    assert(c.take_slept() == 1);
    assert(c.take_slept() == 0);          // read once
    assert(std::strncmp(g_said, "codec: standby took", 19) == 0);

    // A wake answers nothing to the idle tick, and logs its time.
    assert(c.start(0));
    settle(c);
    assert(g_last == 0 && c.take_slept() == 0);
    assert(std::strncmp(g_said, "codec: awake from standby in", 28) == 0);

    // The driver refuses: the tick hears it, and may ask again.
    g_rc = -5;
    assert(c.start(1));
    settle(c);
    assert(c.take_slept() == -1);
    g_rc = 0;
    assert(c.start(1));
    settle(c);
    assert(c.take_slept() == 1 && g_writes == 4);
    std::puts("codec_standby: ok");
}
