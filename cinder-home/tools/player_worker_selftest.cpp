// player_worker.h with a slow stand-in for Sony's player: what is handed over runs in order and
// one at a time, what needs an answer waits, and a call that never returns ends the calls.
#define CINDER_ASYNC_PLAYER 1
#include "player_worker.h"

#include <cstdio>
#include <string>

static int fails = 0;
static void eq(const char* what, const std::string& got, const std::string& want) {
    const bool ok = got == want;
    std::printf("  %s   %s (got %s, want %s)\n", ok ? "ok " : "BAD", what, got.c_str(), want.c_str());
    if (!ok) ++fails;
}
static void eq(const char* what, long long got, long long want) { eq(what, std::to_string(got), std::to_string(want)); }

static std::string g_log;             // what ran; only ever touched by one call at a time
static std::atomic<bool> g_gate{false}, g_hang{false};
static void nap(int ms) { struct timespec t = {0, ms * 1000000L}; nanosleep(&t, nullptr); }
static int call(const char* name, int rc = 0) {
    g_log += name;
    nap(5);                           // long enough for two at once to show up as a torn log
    g_log += ' ';
    return rc;
}
static int held() { while (!g_gate.load()) nap(1); return call("held"); }
static void begun() { while (worker::st().since.load() == 0) nap(1); }   // the thread is in a call
static std::string log() { std::string s; s.swap(g_log); return s; }

int main() {
    using namespace worker;
    std::printf("nobody defers\n");
    eq("the call's own answer", via(kCall, [] { return call("a", 7); }), 7);
    eq("it ran here", log(), "a ");

    std::printf("handed over\n");
    defer(true);
    eq("0 at once, whatever it will answer", via(kCall, [] { return held(); }), 0);
    via(kCall, [] { return call("next", 5); });
    via(kState, [] { return call("play"); });
    via(kState, [] { return call("pause"); });
    via(kSeek, [] { return call("seek1"); });
    via(kSeek, [] { return call("seek2"); });
    eq("busy", busy(), 1);
    defer(false);
    g_gate = true;
    eq("a call with an answer waits for them", direct([] { return call("uri", 3); }), 3);
    eq("in order, the last state and seek only", log(), "held next pause seek2 uri ");
    eq("idle", busy(), 0);
    eq("a next that failed says nothing", take_failure(), kNone);

    std::printf("a new start\n");
    g_gate = false;
    defer(true);
    via(kCall, [] { return held(); });
    begun();
    via(kCall, [] { return call("next"); });
    via(kStart, [] { return call("start1", -3); });
    after_start([] { call("gain1"); });
    via(kStart, [] { return call("start2"); });
    after_start([] { call("gain2"); });
    g_gate = true;
    settle();
    eq("drops what had not run", log(), "held start2 gain2 ");
    eq("the one dropped is no failure", take_failure(), kNone);

    via(kStart, [] { return call("start", -3); });
    after_start([] { call("gain"); });
    settle();
    eq("no gain for a refused one", log(), "start ");
    eq("which is reported", take_failure(), kStartFailed);
    eq("once", take_failure(), kNone);
    via(kPrev, [] { return call("prev", -1); });
    settle();
    eq("so is a refused previous", take_failure(), kPrevFailed);
    log();

    std::printf("a call that hangs\n");
    via(kCall, [] { while (!g_hang.load()) nap(1); return call("late"); });
    begun();
    via(kCall, [] { return call("never"); });
    nap(30);
    eq("not given up on early", stuck(10000), 0);
    eq("given up on", stuck(20), 1);
    eq("for good", stuck(10000), 1);
    eq("nothing waits for it", busy(), 0);
    eq("no more hand-overs", via(kCall, [] { return call("x"); }), -1);
    defer(false);
    eq("nor calls here", direct([] { return call("x"); }), -1);
    g_hang = true;                    // it comes back after all
    nap(60);
    eq("and what waited behind it never runs", log(), "late ");

    std::printf(fails ? "player_worker_selftest: FAILED\n" : "player_worker_selftest: all passed\n");
    return fails;
}
