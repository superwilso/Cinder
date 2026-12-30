// dsd_native.h — what Settings ▸ Play DSD natively sends to Sony's sound service, and when.
//
// Two of the service's settings decide it (analysis/RE_walkmanone_tunings.md section 10):
//   builtin_dsd_process_mode   1 = native, 2 = convert. For every built-in jack.
//   se_hp_dsd_native_enabled   the 3.5 mm jack needs this one as well.
//
// An NW-A50 starts converting on its one jack. A ZX300 can start native on both: one with Walkman One
// (2026-12-28) read the mode as 1 and had `persist.sys.sony.icx.sehp.dsd` set to 1, and Sony's player
// sent DSD_U8 to its 4.4 mm jack and to its 3.5 mm jack. So "off" has to give back what this player
// started with. Sending the A50's 2 and 0 there would convert DSD until the next restart, which
// Sony's own player would not have done.
//
// `start` is the mode, read just before the first send. After a crash it can be Cinder's own 1 from
// before; on an A50 that still converts, because its jack needs the second setting too (measured,
// DEVICE_CHECKLIST 44.3).
//
// `se_start` is the 3.5 mm setting. The service cannot be asked: that key reads back 0 on a jack that
// is playing native (44.3, and the ZX300 above). The property is what Sony's own feature check reads
// (DmpFeature::IsFeaturedSeHpDsdNative), and Cinder never writes it, so it stays the player's answer.
#pragma once

struct CinderDsdNative {
    int sent = -1;      // the switch as last sent, -1 = nothing sent since this process started
    int start = -1;     // the mode the service had before the first send, -1 = not read
    int se_start = -1;  // Sony's 3.5 mm answer: 1 = native, 0 = not, -1 = not read

    // Is there anything to send? Nothing goes out until the switch has been on once.
    bool due(int want) const { return want != sent && !(sent < 0 && !want); }
    // Is the starting state still to be read? Only before the first send: after it, the mode is ours.
    bool ask_start() const { return sent < 0; }
    // The mode to send. An unread or odd starting value counts as an A50's: convert.
    int mode(int want) const { return want || start == 1 ? 1 : 2; }
    // The 3.5 mm setting to send, or -1 for nothing. Off sends 0 only where the jack was not native
    // to begin with. Not read: an A50's mode says it was not, a native one leaves it alone.
    int se(int want) const
    {
        if (want) return 1;
        return se_start == 0 || (se_start < 0 && start != 1) ? 0 : -1;
    }
};
