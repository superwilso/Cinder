// jackedge_selftest — the headphone-unplug rule, checked on the host.
//
// Includes src/jack_edge.h, the same header main.cpp uses. The rule is small enough to look
// obviously right and was still written wrong first time (it paused on plug-IN), which is the
// entire argument for this file.
#include "../src/jack_edge.h"
#include <cstdio>
#include <initializer_list>

static int fails = 0;
static void check(bool ok, const char* what)
{
    std::printf("  %s %s\n", ok ? "PASS" : "FAIL", what);
    if (!ok) fails++;
}

int main()
{
    std::printf("jack unplug edge self-test\n");

    // The cases that must act.
    check(cinder_jack_should_pause(2, 0) == 1, "balanced (2) -> empty (0) pauses");
    check(cinder_jack_should_pause(1, 0) == 1, "3.5 mm (1) -> empty (0) pauses");
    check(cinder_jack_should_pause(2, 1) == 1, "balanced out, 3.5 mm still in: pauses");

    // Everything else must not.
    check(cinder_jack_should_pause(0, 2) == 0, "a balanced plug going IN does not pause");
    check(cinder_jack_should_pause(0, 1) == 0, "a 3.5 mm plug going in does not pause");
    check(cinder_jack_should_pause(2, 2) == 0, "no change does not pause");
    check(cinder_jack_should_pause(0, 0) == 0, "still empty does not pause (not level-triggered)");
    check(cinder_jack_should_pause(1, 2) == 0, "balanced in beside a 3.5 mm plug does not pause");

    // Boot and failure states.
    check(cinder_jack_should_pause(-1, 0) == 0, "first observation of the boot only seeds");
    check(cinder_jack_should_pause(-1, 2) == 0, "…whatever it sees");
    check(cinder_jack_should_pause(2, -1) == 0, "an unreadable node never acts on a guess");

    std::printf("one jack (NW-A50): the route is the switch\n");
    for (int btl = -1; btl <= 0; ++btl)
        for (int se = -1; se <= 4; ++se) {
            check(cinder_jack_route(0, se, btl) == CINDER_JACK_EMPTY, "0 is empty, whatever the controls read");
            for (int sw : { 1, 2, 5 })
                check(cinder_jack_route(sw, se, btl) == CINDER_JACK_SE, "1, 2 and 5 are a plug");
        }
    check(cinder_jack_route(-1, 1, 1) == -1, "no switch: cannot tell");

    std::printf("two jacks (NW-ZX300): the switch holds the last event\n");
    check(cinder_jack_route(2, 1, 0) == CINDER_JACK_SE, "3.5 mm in (measured: 2, se 1, btl 0)");
    check(cinder_jack_route(4, 0, 1) == CINDER_JACK_BTL, "4.4 mm in (measured: 4, se 0, btl 1)");
    check(cinder_jack_route(4, 0, 0) == CINDER_JACK_BTL, "4.4 mm in, the controls not re-read yet");
    check(cinder_jack_route(3, 0, 1) == CINDER_JACK_EMPTY, "4.4 mm out (3, not 0), btl still the old answer");
    check(cinder_jack_route(3, 1, 0) == CINDER_JACK_SE, "4.4 mm out with a 3.5 mm plug still in");
    check(cinder_jack_route(3, 4, 0) == CINDER_JACK_EMPTY, "an aerial is not headphones");
    check(cinder_jack_route(3, -1, 0) == -1, "4.4 mm out, 3.5 mm not read yet: wait");
    check(cinder_jack_route(2, 1, 1) == CINDER_JACK_BTL, "3.5 mm in beside a 4.4 mm plug: still balanced");
    check(cinder_jack_route(0, 0, 1) == CINDER_JACK_BTL, "3.5 mm out beside a 4.4 mm plug: still balanced");

    std::printf(fails ? "FAILED\n" : "ALL PASS\n");
    return fails ? 1 : 0;
}
