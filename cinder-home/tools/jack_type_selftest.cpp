// The plug type off the render thread (src/jack_type.h).
#include "../src/jack_type.h"
#include <cassert>
#include <cstdio>
#include <unistd.h>

static std::atomic<bool> g_hold{false};
static std::atomic<int> g_type{1}, g_reads{0};

static int fake_read() {
    while (g_hold.load()) usleep(1000);   // the driver's mutex, held as long as the test likes
    g_reads.fetch_add(1);
    return g_type.load();
}
static void settle(const JackType& j) {
    for (int i = 0; i < 2000 && j.busy(); i++) usleep(1000);
    assert(!j.busy());
}

int main() {
    JackType j{fake_read};
    assert(j.type() == -1);

    // The caller is back at once and keeps the old answer until the driver lets go.
    g_hold = true;
    assert(j.ask());
    assert(j.busy() && !j.ask());   // one read at a time
    assert(j.type() == -1);
    g_hold = false;
    settle(j);
    assert(j.type() == 1 && g_reads == 1);

    // Another plug: a new read, a new answer.
    g_type = 3;
    assert(j.ask());
    settle(j);
    assert(j.type() == 3 && g_reads == 2);
    std::puts("jack_type: ok");
}
