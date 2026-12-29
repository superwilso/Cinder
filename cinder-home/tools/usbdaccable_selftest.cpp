// usbdaccable_selftest — when a pulled cable ends USB-DAC mode, checked on the host (src/usb_dac_cable.h).
#include "../src/usb_dac_cable.h"
#include <cstdio>

static int fails = 0;
static void check(bool ok, const char* what)
{
    std::printf("  %s %s\n", ok ? "PASS" : "FAIL", what);
    if (!ok) fails++;
}
// Did it end within `n` seconds of this?
static bool ends(CinderUsbDacCable& c, bool on, bool cable, int n)
{
    bool e = false;
    for (int i = 0; i < n; i++) e |= c.ended(on, cable);
    return e;
}

int main()
{
    std::printf("USB-DAC cable self-test\n");
    CinderUsbDacCable c;
    check(!ends(c, true, false, 600), "switched on before the cable goes in: it waits");
    check(!ends(c, true, true, 600), "a cable that stays in ends nothing");
    check(!ends(c, true, false, USB_DAC_UNPLUG_TICKS - 1), "a short gap ends nothing");
    check(!ends(c, true, true, 1) && !ends(c, true, false, USB_DAC_UNPLUG_TICKS - 1), "and the count starts over");
    check(c.ended(true, false), "out for ten seconds ends it");
    check(!ends(c, true, false, 600), "once");
    ends(c, true, true, 1);
    ends(c, false, false, 1);
    check(!ends(c, true, false, 600), "the next session starts afresh");

    // Plugged in again.
    CinderUsbDacCable r;
    auto pulled = [&] { ends(r, true, true, 1); ends(r, true, false, USB_DAC_UNPLUG_TICKS); };
    pulled();
    check(!r.returned(false, false, false), "no computer yet: nothing");
    check(!r.returned(false, false, true) && !r.returned(false, false, false) && !r.returned(false, false, true),
          "a flicker is not a computer");
    check(r.returned(false, false, true), "a computer back for two seconds starts it again");
    check(!r.returned(false, false, true) && !r.returned(false, false, true), "once");
    pulled();
    r.returned(false, true, false);
    check(!r.returned(false, false, true) && !r.returned(false, false, true), "not after a song was played");
    ends(r, true, true, 5);
    ends(r, false, true, 5);
    check(!r.returned(false, false, true) && !r.returned(false, false, true), "not after Stop");
    std::printf(fails ? "%d check(s) failed\n" : "all checks passed\n", fails);
    return fails ? 1 : 0;
}
