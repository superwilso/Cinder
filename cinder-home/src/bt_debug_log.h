// bt_debug_log.h — the Bluetooth debug log (community request B6).
//
// Moved out of main.cpp (2026-12-15); behaviour unchanged. Not self-contained: included once, inside main.cpp's anonymous namespace, at the point where this section used to sit, and relies on everything declared above it there.
#pragma once

// ── Bluetooth debug log (community request B6, docs/archive/PLAN_community_2026-09-23.md) ─────────────
// Bluetooth ▸ THIS DEVICE ▸ Debug log turns on the MTK stack's HCI capture:
// BtCommonServiceClient::SetHciLogEnabled(const bool&), client vtable slot 26. Measured with
// `cinder-probe --btlink hci on` on 2026-08-19: /tmp/hci_sniffer_log_<YYYYMMDDhhmmss>.cfa appears at
// once and grows with traffic, and despite the extension it is a plain btsnoop file (Wireshark
// opens it as-is). Every "won't connect" report can then arrive with the evidence.
//
// /tmp is RAM (32 MB), so the switch is never persisted (every boot starts with it off), and the
// capture is cut at HCI_LOG_MAX: that part is copied to the drive root, the RAM copy removed, and a
// new part started, up to HCI_LOG_PARTS, so a fault that comes and goes (#44: a speed change
// minutes into a listen) can still be caught. 4 MB is about a minute of SBC XQ, 30 s of LDAC. DEVICE-UNVERIFIED from this app: mtkbt runs as root, and if its umask makes the file
// 0600 this uid cannot read it — the copy then fails, says so in a toast and the log, and the
// capture is still there for `adb pull`.
static bool g_hci_log_on = false;
static bool g_hci_want = false;
static const long HCI_LOG_MAX = 4L * 1024 * 1024;
static const int HCI_LOG_PARTS = 15;          // 60 MB on the drive at most
static int g_hci_parts = 0;

static void hci_log_apply() {
    enum { VIDX_SetHciLogEnabled = 26 };
    void* c = bt_common();
    if (!c) { clog_("bt-log: no BtCommonServiceClient — the debug log is unavailable"); return; }
    typedef void (*fnb)(void*, const bool*);
    bool on = g_hci_want;
    ((fnb)bt_slot(c, VIDX_SetHciLogEnabled))(c, &on);
}

// The newest capture in /tmp ("" if none), and its size.
static std::string hci_log_newest(long* size) {
    std::string best;
    time_t best_t = 0;
    *size = 0;
    DIR* d = opendir("/tmp");
    if (!d) return best;
    while (struct dirent* e = readdir(d)) {
        const char* n = e->d_name;
        size_t len = std::strlen(n);
        if (std::strncmp(n, "hci_sniffer_log_", 16) != 0 || len < 20 || std::strcmp(n + len - 4, ".cfa") != 0)
            continue;
        std::string p = std::string("/tmp/") + n;
        struct stat st;
        if (stat(p.c_str(), &st) == 0 && (best.empty() || st.st_mtime >= best_t)) {
            best = p;
            best_t = st.st_mtime;
            *size = (long)st.st_size;
        }
    }
    closedir(d);
    return best;
}

// Copy the newest capture to the drive root as cinder-bt-log-<stamp>.btsnoop, then remove it from
// RAM. `why` prefixes the toast ("Log full (4 MB). "); `quiet` logs without a toast.
static void hci_log_save(const char* why, bool quiet = false) {
    char msg[200];
    if (g_msc_active) {
        std::snprintf(msg, sizeof msg, "%sBluetooth log kept in /tmp: the drive is with the PC", why);
        clog_(msg); cinder_toast(msg);
        return;
    }
    long size = 0;
    std::string src = hci_log_newest(&size);
    if (src.empty()) {
        std::snprintf(msg, sizeof msg, "%sNo Bluetooth log was written", why);
        clog_(msg); cinder_toast(msg);
        return;
    }
    std::string base = src.substr(src.rfind('/') + 1);             // hci_sniffer_log_<stamp>.cfa
    std::string stamp = base.substr(16, base.size() - 16 - 4);
    std::string dst = "/contents/cinder-bt-log-" + stamp + ".btsnoop";
    std::string tmp = dst + ".tmp";
    FILE* in = std::fopen(src.c_str(), "rb");
    if (!in) {
        std::snprintf(msg, sizeof msg, "%sCould not read the Bluetooth log (%s); adb pull %s",
                      why, std::strerror(errno), src.c_str());
        clog_(msg); cinder_toast(msg);
        return;
    }
    FILE* out = std::fopen(tmp.c_str(), "wb");
    if (!out) {
        std::snprintf(msg, sizeof msg, "%sCould not write the Bluetooth log (%s)", why, std::strerror(errno));
        std::fclose(in);
        clog_(msg); cinder_toast(msg);
        return;
    }
    char buf[16384];
    long copied = 0;
    bool ok = true;
    size_t n;
    while (copied < 2 * HCI_LOG_MAX && (n = std::fread(buf, 1, sizeof buf, in)) > 0) {
        if (std::fwrite(buf, 1, n, out) != n) { ok = false; break; }
        copied += (long)n;
    }
    std::fclose(in);
    ok = (std::fclose(out) == 0) && ok;
    if (!ok || std::rename(tmp.c_str(), dst.c_str()) != 0) {
        unlink(tmp.c_str());
        std::snprintf(msg, sizeof msg, "%sCould not save the Bluetooth log to the drive", why);
        clog_(msg); cinder_toast(msg);
        return;
    }
    unlink(src.c_str());   // the RAM copy; harmless if this uid may not
    std::snprintf(msg, sizeof msg, "%sBluetooth log saved: %s", why, dst.c_str() + 10);
    clog_(msg);
    if (!quiet) cinder_toast(msg);
}

// CINDER_ACT_BT_DEBUG_LOG. The IPC is guarded; the file copy is plain IO and is not.
void apply_bt_debug_log() {
    g_hci_want = cinder_get_bt_debug_log() != 0;
    run_guarded("carry_out: Bluetooth debug log", 4, hci_log_apply);
    g_hci_log_on = g_hci_want;
    g_hci_parts = 0;
    clog_(g_hci_want ? "bt-log: HCI capture ON (/tmp/hci_sniffer_log_*.cfa)" : "bt-log: HCI capture OFF");
    if (!g_hci_want) hci_log_save("");
}

// 1 Hz: at the size limit, save the part and start the next, so a forgotten switch cannot fill
// RAM; after HCI_LOG_PARTS it stops, so it cannot fill the drive either.
static void hci_log_tick() {
    if (!g_hci_log_on) return;
    long size = 0;
    if (hci_log_newest(&size).empty() || size < HCI_LOG_MAX) return;
    g_hci_want = false;
    run_guarded("pump: Bluetooth debug log limit", 4, hci_log_apply);
    if (++g_hci_parts < HCI_LOG_PARTS) {
        hci_log_save("", true);
        g_hci_want = true;   // mtkbt opens a new file, named by the time
        run_guarded("pump: Bluetooth debug log, next part", 4, hci_log_apply);
        return;
    }
    g_hci_log_on = false;
    cinder_bt_debug_log_stopped();
    char why[64];
    std::snprintf(why, sizeof why, "Log full (%d parts of 4 MB). ", HCI_LOG_PARTS);
    hci_log_save(why);
}
static bool g_msc_seen_usb = false; // saw the cable while in MSC → unplug ends the session
// UNPLUG IS DEBOUNCED TOO, and for the same reason the release below is.
//
// The watcher used to end the session on a SINGLE tick of `!usb_connected()`, while entry needed
// two — an asymmetry with nothing behind it. Measured 2026-09-09 on the reference device: four
// mass-storage sessions in one boot, 8 s to 25 s each, every one torn down mid-transfer. The log
// states the contradiction outright, because the exit handler re-reads the same probe one step
// later and finds the cable present: "left by hand with the cable still in". Nobody's hand was
// anywhere near it. A ~1 Hz sampler on three sysfs nodes, read while the gadget is servicing bulk
// transfers and `ensure_msc_lun()` may be re-binding the LUN, is going to blip; ending a file copy
// on one sample is the bug.
//
// Three ticks (~3 s), matching MSC_OFF_RELEASE_TICKS. A REAL unplug costs nothing by waiting: the
// medium is already gone by then, and all the exit does is remount /contents and restore the log.
static int  g_msc_gone = 0;         // consecutive ticks with no cable WHILE in MSC
static const int MSC_UNPLUG_TICKS = 3;
// EJECT ENDS THE SESSION (#57). "Eject" on a Mac or "Safely remove" on Windows sends SCSI START STOP
// UNIT, and the gadget closes that LUN's file. Once every LUN this session backed reads empty, the
// computer is done with the player: leave mass storage then, as an unplug would, rather than sit in
// the modal until the cable comes out (which is all that ended a session before, and nobody knew).
static bool g_msc_was_backed = false; // LUN0 seen backed this session (not the bind race at entry)
static int  g_msc_ejected = 0;        // consecutive ticks with every LUN empty, cable in
static bool msc_lun_backed(const char* node) {
    char cur[128] = {};
    if (FILE* f = std::fopen(node, "r")) {
        if (!std::fgets(cur, sizeof cur, f)) cur[0] = 0;
        std::fclose(f);
    }
    for (const char* c = cur; *c; ++c)
        if (*c != ' ' && *c != '\t' && *c != '\n') return true;
    return false;
}
// Did the WATCHER ask for this exit, rather than the user? Only the user's own Back/Turn Off may
// latch the refusal below — latching it for a cable the watcher merely thought had gone is how one
// bad sample turned into "auto-MSC stays off until you physically unplug".
static bool g_msc_watch_exit = false;
// THE USER SAID NO. Set when mass storage is left by hand (the Turn Off button, or Back) while the
// PC is still plugged in; cleared when the data host goes away.
//
// Without it the exit is a LOOP, and it was: leaving MSC clears g_msc_active, the very next
// watcher tick sees usb_data_host() still true, and two ticks later auto-MSC hands the volume
// straight back to the PC. Reported 2026-08-17 as "usb mass storage mode can't be turned off when
// the usb is in, the screen keeps coming up" — the modal was not reappearing, it was being
// re-entered, once every couple of seconds, forever.
//
// Latched rather than debounced on purpose: no timeout makes "off" mean off, and the one event
// that can plausibly mean the user changed their mind is unplugging and replugging the cable.
//
// RELEASING IT IS THE SUBTLE HALF, and the first attempt got it wrong (reported 2026-08-17: "the
// msc fix didn't stay"). The obvious release condition — "the data host went away" — is WRONG,
// because leaving mass storage switches the gadget from `mass_storage` back to `adb`, and that
// RE-ENUMERATES: `android0/state` leaves CONFIGURED for a moment, so `usb_data_host()` reads false
// mid-exit, the latch cleared, enumeration finished, and auto-MSC walked straight back in. The
// symptom was identical to having no fix at all.
//
// So the release is keyed on the CABLE, via the broad `usb_connected()` probe (which also reads
// the power-supply nodes and therefore stays true across a gadget re-bind), and it is debounced:
// the cable has to be gone for several consecutive ticks. Both halves matter — the broad probe
// survives the re-enumeration, the debounce survives anything that makes it flicker.
static bool g_msc_user_off = false;
static int  g_msc_off_gone = 0;      // consecutive ticks with no cable at all
static const int MSC_OFF_RELEASE_TICKS = 3;
static int  g_usb_hi = 0;           // debounce: consecutive host-present samples while NOT in MSC
static bool g_usb_asked = false;     // v0.5 "Ask": the question was raised for THIS plug-in; re-armed when the host goes
