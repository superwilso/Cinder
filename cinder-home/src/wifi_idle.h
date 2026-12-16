// A dev-only control for the jack underrun test (DEVICE_CHECKLIST 70).
// Let the regular idle timer run. At expiry, hold only the automatic power-down,
// and only while wired music is playing. A tap on Wi-Fi Off never goes through here.
#pragma once

struct WifiIdleTrial {
    bool held = false;

    // Return true once per hold so a long album does not fill the log.
    bool update(bool due, bool enabled, bool library, int jack, int bt_link) {
        const bool was = held;
        held = due && enabled && library && jack > 0 && bt_link != 1;
        return held && !was;
    }
};
