// usb_dac_cable.h — has the cable been out long enough to end USB-DAC mode, and is it back?
//
// Nothing else ended it. A cable pulled without pressing Stop left the mode on with no computer, and
// USB-DAC counts as sound playing: a dark player then never slept. Mass storage has ended its session
// on an unplug all along (MSC_UNPLUG_TICKS).
//
// Longer than those 3 s: entering the mode takes the gadget off the bus and back, and a computer that
// is only being moved to another port should find the player as it left it.
#pragma once

static const int USB_DAC_UNPLUG_TICKS = 10;   // one tick a second

struct CinderUsbDacCable {
    bool seen = false;   // a cable was in since the mode began: with none yet, the listener is on the way to it
    int gone = 0;
    bool owed = false;   // the cable ended the last session, not the listener
    int back = 0;

    // Once a second. True once, when the mode should end.
    bool ended(bool dac_on, bool cable) {
        if (!dac_on) { seen = false; gone = 0; return false; }
        if (cable) { seen = true; gone = 0; return false; }
        if (!seen || ++gone < USB_DAC_UNPLUG_TICKS) return false;
        seen = false; gone = 0;
        owed = true;
        return true;
    }

    // Once a second. True once, when a computer is back after the cable ended the mode, so nobody has
    // to press Start again. Not after Stop, nor once the player was used for something else (`other`).
    // Two seconds of `host`, as mass storage waits: a cable going in flickers.
    bool returned(bool dac_on, bool other, bool host) {
        if (dac_on || other) owed = false;
        if (!owed || !host) { back = 0; return false; }
        if (++back < 2) return false;
        owed = false; back = 0;
        return true;
    }
};
