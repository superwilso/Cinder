// db_content_selftest — host test for the library store's content, read off the render thread
// (src/db_content.h): it never waits, reads once per change of the file, and never pairs an answer
// with a file it did not come from.
#include "../src/db_content.h"
#include <atomic>
#include <cstdio>
#include <pthread.h>
#include <unistd.h>

static int fails = 0;
static void check(bool ok, const char* what) {
    std::printf("%s  %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok) fails++;
}

static std::atomic<int> g_reads{0};
static std::atomic<bool> g_hold{false}, g_on_caller{false};
static std::atomic<unsigned long long> g_value{0};
static pthread_t g_caller;
static unsigned long long store() {
    if (pthread_equal(pthread_self(), g_caller)) g_on_caller = true;
    ++g_reads;
    while (g_hold) usleep(1000);
    return g_value;
}

// Ask until it answers; the first signature asked for is `sig`, as the frame loop's is.
static bool answer(DbContent& d, unsigned long long& sig, unsigned long long& content) {
    for (int i = 0; i < 5000; ++i) {
        if (d.ask(sig, content)) return true;
        usleep(1000);
    }
    return false;
}

int main() {
    g_caller = pthread_self();
    DbContent d{store};
    unsigned long long sig = 7, content = 99;

    g_value = 42;
    g_hold = true;
    check(!d.ask(sig, content) && !d.ask(sig, content), "while the store is read it says ask again");
    g_hold = false;
    check(answer(d, sig, content) && sig == 7 && content == 42, "then it answers");
    check(!g_on_caller, "the read was not on the caller's thread");
    check(d.ask(sig, content) && content == 42 && g_reads == 1, "a file that has not moved is not read again");

    // The file moves during a read: the answer names the file it began on.
    g_hold = true;
    sig = 8;
    check(!d.ask(sig, content), "a file that moved is read");
    sig = 9;
    g_hold = false;
    check(answer(d, sig, content) && sig == 8, "the answer keeps the older file's signature");
    sig = 9;
    check(answer(d, sig, content) && sig == 9 && g_reads == 3, "so the newer file is read next");

    // A busy store is "cannot tell", told once and never kept.
    g_value = 0;
    sig = 10;
    check(answer(d, sig, content) && sig == 10 && content == 0, "a store that cannot be read answers 0");
    g_value = 43;
    check(!d.ask(sig, content), "and is read again when asked again");
    check(answer(d, sig, content) && content == 43, "with its answer once it can be");

    std::printf(fails ? "\n%d FAILED\n" : "\nall ok\n", fails);
    return fails != 0;
}
