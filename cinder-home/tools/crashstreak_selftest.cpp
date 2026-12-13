// crashstreak_selftest — host test for src/crash_streak.h, the rule that one crash is survived and
// a second one is not (2026-12-12: a single Receiver crash after 4.9 h had put the player on stock).
// Includes the header main.cpp's fault handler uses, so this tests the shipping code.
#include <cstdio>
#include <cstdlib>
#include <string>
#include "../src/crash_streak.h"

static int fails = 0;
static void check(bool ok, const char* what) { std::printf("  %-4s %s\n", ok ? "ok" : "FAIL", what); if (!ok) fails++; }

int main() {
    char tmpl[] = "/tmp/crashstreakXXXXXX";
    if (!mkdtemp(tmpl)) return 2;
    const std::string f = std::string(tmpl) + "/crash_streak";

    int n = crash_streak_record(f.c_str());
    check(n == 1, "the first crash counts one");
    check(!crash_streak_latches(n, false), "…and does not latch: one crash is survived");
    check(crash_streak_latches(n, true), "…unless it was a heap abort, which latches at once");

    n = crash_streak_record(f.c_str());
    check(n == 2, "a second crash with no clear in between counts two");
    check(crash_streak_latches(n, false), "…and latches: that is a loop");

    unlink(f.c_str());
    n = crash_streak_record(f.c_str());
    check(n == 1 && !crash_streak_latches(n, false), "ten healthy minutes (the file is removed): back to one free crash");

    { FILE* g = fopen(f.c_str(), "w"); fputs("zz", g); fclose(g); }
    n = crash_streak_record(f.c_str());
    check(n == 1, "a garbled file reads as none");
    { FILE* g = fopen(f.c_str(), "w"); fputs("9", g); fclose(g); }
    n = crash_streak_record(f.c_str());
    check(n == 9 && crash_streak_latches(n, false), "a full count stays a single digit and latches");

    n = crash_streak_record((std::string(tmpl) + "/no/such/dir/x").c_str());
    check(n == -1 && crash_streak_latches(n, false), "no /data to write: latch, the old behaviour");

    unlink(f.c_str()); rmdir(tmpl);
    std::printf(fails ? "crashstreak: %d FAIL\n" : "crashstreak: all ok\n", fails);
    return fails ? 1 : 0;
}
