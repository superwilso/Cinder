// usb_dac_cable.h — has the cable been out long enough to end USB-DAC mode?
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

    // Once a second. True once, when the mode should end.
    bool ended(bool dac_on, bool cable) {
        if (!dac_on) { seen = false; gone = 0; return false; }
        if (cable) { seen = true; gone = 0; return false; }
        if (!seen || ++gone < USB_DAC_UNPLUG_TICKS) return false;
        seen = false; gone = 0;
        return true;
    }
};
