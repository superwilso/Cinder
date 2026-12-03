// firmware.h — which firmware this player runs, as main.cpp needs to know it. Included by main.cpp
// after clog_, which both functions log through; not a standalone header.
//
// Two questions with two answers, kept apart on purpose:
//   - Walkman One or stock: `/system/etc/.mod`, the tree Walkman One re-applies at every boot and
//     the marker install_cinderhome.sh reads. Logged at every start for the PC installer, which
//     picks the update package from it (installer/src/device.rs, issue #62).
//   - Walkman One 3.02's sound library: matched by size, for its effect chain. Other Walkman One
//     versions are not this library, so that line is no answer to the first question.
#ifndef CINDER_FIRMWARE_H
#define CINDER_FIRMWARE_H

static void log_firmware() {
    struct stat st;
    clog_(::stat("/system/etc/.mod", &st) == 0 && S_ISDIR(st.st_mode)
              ? "firmware: Walkman One (/system/etc/.mod)" : "firmware: stock");
}

// Is Sony's six-band EQ (Clear Bass) in this player's effect chain? Stock's chain has it (seen
// 2026-10-25: the mono shim adds eq10band "after eq6band" on stock 1.02). On Walkman One 3.02 it is
// there only after cinder-chain.sh has pointed one chain entry at it: one byte, 0x8e at 0x6f918 of
// a 3306868-byte library (analysis/RE_clear_bass.md 6.3). An unpatched Walkman One library reads as
// "no", and the Clear Bass row is then never drawn.
//
// The same size also identifies the library as Walkman One 3.02's, with or without that byte: a
// chain of i2f dseehxcustom heq dynamicnormalizer attn eq10band eqtone alc dcphaselinear vinylizer
// f2i, so no vpt, clearphase or dseeai (analysis/RE_sound_service.md section 3).
static int g_w1_chain = 0;
static bool clear_bass_in_chain() {
    static int known = -1;
    if (known < 0) {
        known = 0;
        struct stat st;
        const char* lib = "/system/vendor/sony/lib/libSoundServiceFw.so";
        int fd = ::open(lib, O_RDONLY | O_CLOEXEC);
        unsigned char b = 0;
        if (fd >= 0) {
            g_w1_chain = ::fstat(fd, &st) == 0 && st.st_size == 3306868;
            if (!g_w1_chain || (::pread(fd, &b, 1, 0x6f918) == 1 && b == 0x8e))
                known = 1;
            ::close(fd);
        }
        if (g_w1_chain) clog_("sound: Walkman One sound library (no VPT, Clear Phase or DSEE AI in its chain)");
        clog_(known ? "sound: Clear Bass available (six-band EQ is in the chain)"
                    : "sound: Clear Bass not available on this sound library");
    }
    return known == 1;
}
#endif
