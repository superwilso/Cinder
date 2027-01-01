// holdseek_selftest — the side keys' tap and hold (src/hold_seek.h, the header main.cpp uses).
//
// What is protected: a tap skips; a hold never does; the preview moves on the volume rocker's ramp;
// a release that never comes ends it.
#include "../src/hold_seek.h"
#include <cstdio>

static int fails = 0;
static void check(bool ok, const char* what)
{
    std::printf("  %s %s\n", ok ? "PASS" : "FAIL", what);
    if (!ok) fails++;
}

static cinder_hold_key press(int dir)
{
    cinder_hold_key h = {};
    cinder_hold_seek_press(&h, 106, 13, dir, 3, 1000);
    return h;
}

int main()
{
    std::printf("hold-to-seek self-test\n");

    cinder_hold_key h = press(1);
    check(cinder_hold_seek_deadline(&h) == 1500, "the loop is due when the press becomes a hold");
    check(cinder_hold_seek_tick(&h, 1499) == 0, "nothing moves before that");
    check(cinder_hold_seek_release(&h, 105, 100, 1100) == CINDER_HOLD_SEEK_NOT_OURS,
          "another key's release is not its business");
    check(cinder_hold_seek_release(&h, 106, 499, 1499) == CINDER_HOLD_SEEK_SKIP, "a tap skips");
    check(cinder_hold_seek_deadline(&h) == -1, "then nothing is owed");

    h = press(1);
    check(cinder_hold_seek_tick(&h, 1500) == 1, "held 500 ms: the first step, one second");
    check(cinder_hold_seek_deadline(&h) == 1620, "the next is 120 ms on");
    check(cinder_hold_seek_tick(&h, 1619) == 0, "not sooner");
    check(cinder_hold_seek_tick(&h, 2499) == 1, "one second a step for the hold's first second");
    check(cinder_hold_seek_tick(&h, 2700) == 2, "then two");
    check(cinder_hold_seek_tick(&h, 3600) == 4, "then four");
    check(cinder_hold_seek_tick(&h, 5100) == 8, "then eight");
    check(cinder_hold_seek_release(&h, 106, 4100, 5100) == CINDER_HOLD_SEEK_SEEK, "release seeks");

    h = press(-1);
    check(cinder_hold_seek_tick(&h, 1500) == -1, "REW moves back");

    h = press(1);
    check(cinder_hold_seek_release(&h, 106, 900, 1900) == CINDER_HOLD_SEEK_SEEK,
          "a hold the loop slept through still does not skip");
    h = press(1);
    check(cinder_hold_seek_release(&h, 106, 80, 1900) == CINDER_HOLD_SEEK_SKIP,
          "a tap read late is still a tap");
    h = press(1);
    check(cinder_hold_seek_release(&h, 106, -5000, 1060) == CINDER_HOLD_SEEK_SKIP,
          "a clock set back mid-press: the loop's clock decides");
    h = press(1);
    cinder_hold_seek_tick(&h, 1500);
    check(cinder_hold_seek_release(&h, 106, 3, 1600) == CINDER_HOLD_SEEK_SEEK,
          "nothing skips once the bar has moved");

    h = press(1);
    check(cinder_hold_seek_tick(&h, 61000) == 8, "60 s is still a hold");
    check(cinder_hold_seek_tick(&h, 61200) == CINDER_HOLD_SEEK_GIVE_UP, "past it, given up");
    check(cinder_hold_seek_tick(&h, 61400) == 0 && cinder_hold_seek_deadline(&h) == -1,
          "…once, and the loop sleeps again");
    check(cinder_hold_seek_release(&h, 106, 61000, 62000) == CINDER_HOLD_SEEK_NOTHING,
          "its release neither skips nor seeks");

    h = press(1);
    h.dropped = 1;
    check(cinder_hold_seek_release(&h, 106, 50, 1050) == CINDER_HOLD_SEEK_NOTHING,
          "a dropped hold's release does nothing");

    std::printf(fails ? "hold-to-seek self-test: %d FAILED\n" : "hold-to-seek self-test: ok\n", fails);
    return fails ? 1 : 0;
}
