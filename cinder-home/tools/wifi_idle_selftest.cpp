// Wired playback control for the Wi-Fi power-down trial, DEVICE_CHECKLIST 70.
#include "../src/wifi_idle.h"
#include <cassert>

int main() {
    WifiIdleTrial t;
    // Without the marker the usual two-minute rule still fires.
    assert(!t.update(true, false, true, 2, 0) && !t.held);
    assert(!t.update(false, true, true, 2, 0) && !t.held);
    assert(t.update(true, true, true, 2, 0) && t.held);
    assert(!t.update(true, true, true, 2, 0) && t.held);
    // Pause, a wake, removing the marker, unplugging or switching to Bluetooth
    // must each release the hold, even if another input is unchanged.
    assert(!t.update(true, true, false, 2, 0) && !t.held);
    assert(t.update(true, true, true, 1, 0));
    assert(!t.update(false, true, true, 1, 0) && !t.held);
    assert(t.update(true, true, true, 1, 0));
    assert(!t.update(true, false, true, 1, 0) && !t.held);
    assert(t.update(true, true, true, 2, 0));
    assert(!t.update(true, true, true, 0, 0) && !t.held);
    assert(t.update(true, true, true, 2, 0));
    assert(!t.update(true, true, true, 2, 1) && !t.held);
    assert(!t.update(true, true, true, -1, 0) && !t.held);
}
