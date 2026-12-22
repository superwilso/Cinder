// A slow switch off the render thread, last request wins (src/latest_write.h).
#include "../src/latest_write.h"
#include <cassert>
#include <cstdio>
#include <unistd.h>

static std::atomic<bool> g_hold{false};
static std::atomic<int> g_state{-1}, g_writes{0}, g_inside{0};

static void fake_write(int v) {
    assert(g_inside.fetch_add(1) == 0);   // one at a time
    while (g_hold.load()) usleep(1000);
    g_state.store(v);
    g_writes.fetch_add(1);
    g_inside.fetch_sub(1);
}
static void settle(const LatestWrite& w) {
    for (int i = 0; i < 2000 && (w.busy() || g_inside.load()); i++) usleep(1000);
    assert(!w.busy());
}

int main() {
    LatestWrite w{fake_write};
    // The caller is back at once; the opposite asked for meanwhile is what stays.
    g_hold = true;
    w.ask(0);
    assert(w.busy() && g_state == -1);
    while (!g_inside.load()) usleep(1000);   // the first write is under way
    w.ask(1);
    w.ask(0);
    w.ask(1);
    g_hold = false;
    settle(w);
    assert(g_state == 1 && g_writes == 2);
    // Many quick flips: the last one always lands, never two at once.
    for (int i = 0; i < 2000; i++) w.ask(i & 1);
    w.ask(7);
    for (int i = 0; i < 2000 && g_state != 7; i++) usleep(1000);
    settle(w);
    assert(g_state == 7);
    std::puts("latest_write: ok");
}
