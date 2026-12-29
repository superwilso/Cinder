// contents_taken.h — /contents taken without us (Sony auto-MSC), and what follows it up to the library fingerprint.
//
// Moved out of main.cpp (2026-12-15); behaviour unchanged. Not self-contained: included once, inside main.cpp's anonymous namespace, at the point where this section used to sit, and relies on everything declared above it there.
#pragma once

// ── /contents taken WITHOUT US ───────────────────────────────────────────────────────────────
// We are not the only thing on this device that answers a USB cable. Sony's own hagodaemon writes
// the contents partition into the mass-storage LUN and unmounts it — `fsg_store_file
// file=/emmc@contents` in dmesg — which is SONY's auto-MSC, not ours, and it needs no cooperation
// from the Home app to happen.
//
// On the dev channel our auto-MSC is deliberately off (adb and mass storage cannot both own the
// port), so nothing on our side ever enters a session: g_msc_active stays false, the exit path
// that remounts is never reached, and /contents simply stays gone for the rest of the boot. What
// the user sees is a player with no music, no album art and no library — and no explanation, since
// cinderhome.log lives on /contents too and its writes go to an inode nothing can read any more.
// Observed 2026-09-01: five minutes into a boot with the cable in, `grep contents /proc/mounts`
// empty, /data/mnt/internal (a symlink to /contents) empty, and the app perfectly healthy.
//
// So: if we did not hand the volume over and it is missing anyway, take it back. cinder-msc's own
// `off` path is exactly the right tool — it releases the LUN BEFORE remounting, so the host and
// the kernel never hold the same vfat at once, and it mounts /contents itself rather than trusting
// init's mount_msc1, which is `oneshot` and will not re-run within a boot.
//
// GATED ON g_msc_active, which is what makes this safe: a session we DID start (the modal, the
// stable channel's auto-MSC) sets it, so a real transfer the user asked for is never interrupted.
// This fires only in the state where the user was never told anything was happening — and in that
// state the device is useless until someone remounts it.
//
// Backed off rather than retried per tick: if the reclaim cannot work (the host holding the medium
// open, say) then hammering it once a second is a thousand pointless remount attempts an hour, and
// the log line is at the attempt, not the caller, so the back-off throttles both.
static int g_contents_gone = 0;                    // consecutive 1 Hz ticks with /contents missing
static int g_contents_wait = 5;                    // ticks to wait before the next attempt
static const int CONTENTS_WAIT_MIN = 5;            // ~5 s: past any handoff window of our own
static const int CONTENTS_WAIT_MAX = 300;          // ~5 min ceiling once it is clearly not working

// Point stdout/stderr at `path`. Returns false only if even /dev/null could not be opened.
//
// THE FALLBACK IS THE POINT. Entering USB-MSC redirects the log OFF /contents precisely because an
// open fd under /contents makes init's `umount /contents` fail EBUSY — the LUN write then fails and
// the PC sees a reader with no medium. The old version silently did nothing when the open failed,
// leaving fds 1 and 2 still on /contents/cinderhome.log: mass storage would break, and the reason
// could not appear in any log, because the log was the thing breaking it. That is not theoretical —
// a whole MSC debugging session was blinded this way when /tmp/cinder_msc.log turned out never to
// have been created.
//
// So: on failure, fall back to /dev/null. Losing the log is a bad outcome; silently failing to
// release /contents is a worse one. The failure is reported BEFORE the switch, while stderr still
// points at the old destination, so the explanation survives in the previous log.
bool redirect_fds(const char* path, int flags) {
    std::fflush(stdout); std::fflush(stderr);
    int fd = open(path, flags, 0644);
    if (fd < 0) {
        std::fprintf(stderr, "[cinder-home] redirect_fds: cannot open %s (errno=%d) — falling back "
                             "to /dev/null so /contents is released\n", path, errno);
        std::fflush(stderr);
        fd = open("/dev/null", O_WRONLY);
        if (fd < 0) {
            std::fprintf(stderr, "[cinder-home] redirect_fds: /dev/null failed too (errno=%d) — "
                                 "fds still on the old target; umount may fail EBUSY\n", errno);
            std::fflush(stderr);
            return false;
        }
    }
    dup2(fd, 1); dup2(fd, 2);
    if (fd > 2) close(fd);
    return true;
}
bool contents_mounted() {
    FILE* f = std::fopen("/proc/mounts", "r");
    if (!f) return false;
    char line[512]; bool found = false;
    while (std::fgets(line, sizeof line, f))
        if (std::strstr(line, " /contents ")) { found = true; break; }
    std::fclose(f);
    return found;
}
// The microSD asks two separate questions: is a card in the slot, and is it mounted? A card that
// is present and NOT mounted is the state in which every album on it looks deleted — the library
// has rows for files nobody can open, and a media scan run then drops them. `mmcblk1` is the slot's
// whole-card node, which exists for any inserted card whether or not it carries a partition table.
static bool sd_card_present() {
    struct stat st;
    return ::stat("/dev/block/mmcblk1", &st) == 0;
}
// `fstype`, when given, receives the mount's type field: `vfat` for a card up to 32 GB, and
// `fuse.exfatfuse` for an exFAT one, which Sony mounts through a FUSE daemon.
static bool sd_card_mounted(char* fstype = nullptr, size_t fstype_len = 0) {
    FILE* f = std::fopen("/proc/mounts", "r");
    if (!f) return false;
    char line[512]; bool found = false;
    while (std::fgets(line, sizeof line, f)) {
        const char* at = std::strstr(line, " /contents_ext ");
        if (!at) continue;
        found = true;
        if (fstype && fstype_len) {
            const char* type = at + std::strlen(" /contents_ext ");
            size_t n = std::strcspn(type, " \n");
            if (n >= fstype_len) n = fstype_len - 1;
            std::memcpy(fstype, type, n);
            fstype[n] = 0;
        }
        break;
    }
    std::fclose(f);
    return found;
}
// Same probe as the launcher's usb_connected(): gadget state / power-supply online.
bool usb_connected() {
    static const char* paths[] = { "/sys/class/android_usb/android0/state",
                                   "/sys/class/power_supply/usb/online",
                                   "/sys/class/power_supply/usb/present" };
    for (const char* p : paths) {
        FILE* f = std::fopen(p, "r");
        if (!f) continue;
        char buf[64] = {};
        (void)!std::fread(buf, 1, sizeof buf - 1, f);
        std::fclose(f);
        if (std::strstr(buf, "CONFIGURED") || buf[0] == '1') return true;
    }
    return false;
}
// STRICT probe: is a real USB DATA HOST (a PC) attached? Only the gadget's own enumeration state
// says that. `usb_connected()` above is deliberately broad — it answers "is a cable in?", which is
// what the launcher's recovery escape wants (fail toward recovery) — but it returns true for a
// plain wall charger too, because power_supply/usb/{online,present} read 1 on any 5 V source.
//
// Using the broad probe to decide auto-MSC was a real bug: on the stable channel, plugging the
// device into a CHARGER would, after the ~2 s debounce, unmount /contents and hand it over as mass
// storage — the library would vanish mid-charge and the "connected to PC" modal would take over the
// screen. It never showed up in testing because the dev channel disables auto-MSC by default
// (dev_skip_auto_msc), which is exactly the channel this has been developed on.
//
// Unreadable node => false: no auto-MSC. That fails toward "nothing happens" (Settings ▸ USB mode
// still enters MSC by hand), never toward yanking the filesystem away on a charger.
bool usb_data_host() {
    FILE* f = std::fopen("/sys/class/android_usb/android0/state", "r");
    if (!f) return false;
    char buf[64] = {};
    (void)!std::fread(buf, 1, sizeof buf - 1, f);
    std::fclose(f);
    return std::strstr(buf, "CONFIGURED") != nullptr;
}

// While /contents is away we log to tmpfs; the file is spliced back into cinderhome.log on exit,
// so the whole MSC session (including failures) is visible afterwards.
static const char* MSC_TMP = "/tmp/cinder_msc.log";

// Log every process holding an fd under /contents — the umount-EBUSY culprits. Pure /proc walk,
// no shell. Output goes to whatever stderr currently is (the tmpfs log during an MSC attempt).
void log_contents_holders() {
    DIR* pd = opendir("/proc");
    if (!pd) return;
    while (dirent* pe = readdir(pd)) {
        if (pe->d_name[0] < '0' || pe->d_name[0] > '9') continue;
        char fdp[64]; std::snprintf(fdp, sizeof fdp, "/proc/%s/fd", pe->d_name);
        DIR* fdd = opendir(fdp);
        if (!fdd) continue;
        bool named = false;
        while (dirent* fe = readdir(fdd)) {
            char lp[128], tgt[256];
            std::snprintf(lp, sizeof lp, "%s/%s", fdp, fe->d_name);
            ssize_t n = readlink(lp, tgt, sizeof tgt - 1);
            if (n <= 0) continue;
            tgt[n] = 0;
            if (std::strncmp(tgt, "/contents", 9) != 0) continue;
            if (!named) {
                char cp[64], comm[64] = {};
                std::snprintf(cp, sizeof cp, "/proc/%s/comm", pe->d_name);
                if (FILE* cf = std::fopen(cp, "r")) {
                    if (std::fgets(comm, sizeof comm, cf)) comm[std::strcspn(comm, "\n")] = 0;
                    std::fclose(cf);
                }
                std::fprintf(stderr, "[cinder-home]   holder pid %s (%s):\n", pe->d_name, comm);
                named = true;
            }
            std::fprintf(stderr, "[cinder-home]     fd -> %s\n", tgt);
        }
        closedir(fdd);
    }
    closedir(pd);
    std::fflush(stderr);
}

// Belt-and-braces after /contents is unmounted: guarantee the gadget's mass-storage LUN actually
// backs /emmc@contents. Stock init's msc trigger normally points it, BUT the dev-channel adb
// compose (or an enumeration race) can leave the LUN file empty — which makes the PC enumerate a
// reader with NO MEDIUM (the "modal shows but no drive appears" symptom). Only acts when the LUN
// is empty, so it's a safe no-op on the paths that already pointed it. Bounces the gadget so the
// host re-enumerates and picks up the freshly-backed disk.

static void ensure_msc_lun() {
    const char* lunf = "/sys/class/android_usb/android0/f_mass_storage/lun/file";
    char cur[128] = {};
    if (FILE* f = std::fopen(lunf, "r")) {
        if (std::fgets(cur, sizeof cur, f)) cur[std::strcspn(cur, "\n")] = 0;
        std::fclose(f);
    }
    const char* s = cur;
    while (*s == ' ' || *s == '\t') ++s;
    static int  lun_fails = 0;
    static long long lun_next_ms = 0;
    if (*s != 0) { lun_fails = 0; lun_next_ms = 0; return; }  // already backed — nothing to do
    // THE RETRY LADDER BELOW MUST NOT RUN EVERY TICK. This function is called from the ~1 Hz
    // housekeeping for the whole MSC session, and the ladder costs about two seconds of sleeps. So
    // on a device where the LUN cannot be backed — the "reader with NO medium" case these comments
    // are about, and one they have seen — the render thread spent two seconds out of every one
    // inside here: a whole MSC session with a UI that does not repaint and a Back button (the only
    // way out of the modal) sampled every other second. Measured off-device with the harness.
    //
    // The fast path above is a single file read and is unaffected; only the failing case backs off.
    if (lun_next_ms != 0 && now_ms() < lun_next_ms) return;
    // The gadget is ALREADY enabled with functions=mass_storage,adb (the sys.sony.config=msc
    // trigger set that). The mass_storage LUN is REMOVABLE, so writing its backing file is a
    // media-INSERT event: the host sees the disk appear with NO re-enumeration. On-device RE
    // (adb, 2026-07-25) proved a bare `echo /emmc@contents > lun/file` — with /contents already
    // unmounted — makes the PC enumerate the full 55.9 GB WALKMAN drive (host: sdf 55.9G vfat).
    // Do NOT enable-cycle here: `enable 0`→`enable 1` re-creates the mass_storage instance and
    // CLEARS lun/file back to empty — THAT was the "modal shows but the LUN stays empty / PC sees
    // a 0-byte reader with NO MEDIUM" bug this function was meant to cure. Write + confirm instead;
    // retry a few times in case a holder is mid-close (EBUSY leaves the write silently empty).
    for (int i = 0; i < 8; ++i) {
        std::system("echo /emmc@contents > "
                    "/sys/class/android_usb/android0/f_mass_storage/lun/file 2>/dev/null");
        char rb[128] = {};
        if (FILE* f = std::fopen(lunf, "r")) {
            if (std::fgets(rb, sizeof rb, f)) rb[std::strcspn(rb, "\n")] = 0;
            std::fclose(f);
        }
        const char* t = rb;
        while (*t == ' ' || *t == '\t') ++t;
        if (*t != 0) {
            // Read back again after a settle. An immediate readback only proves the write reached
            // the node, not that it SURVIVED — anything still reconfiguring the gadget behind us
            // clears it, and reporting success on a LUN that is about to be wiped is worse than
            // reporting nothing, because it sends the next reader looking in the wrong place.
            usleep(400000);
            char rb2[128] = {};
            if (FILE* f2 = std::fopen(lunf, "r")) {
                if (std::fgets(rb2, sizeof rb2, f2)) rb2[std::strcspn(rb2, "\n")] = 0;
                std::fclose(f2);
            }
            const char* t2 = rb2;
            while (*t2 == ' ' || *t2 == '\t') ++t2;
            if (*t2 == 0) {
                clog_("usb-msc: LUN was cleared again right after binding — retrying");
                continue;
            }
            clog_("usb-msc: LUN was empty — bound /emmc@contents (host medium inserted, no re-enum)");
            return;
        }
        usleep(250000); // holder still dropping — retry the media-insert
    }
    lun_next_ms = now_ms() + 10000;
    if (lun_fails < 3) {
        clog_("usb-msc: LUN STILL empty after retries — host will see a reader with NO medium");
        if (++lun_fails == 3)
            clog_("usb-msc: LUN still unbacked after three ladders — retrying every 10 s, quietly");
    }
}

// Forward decl: the MSC entry needs to dismiss its own modal if the handoff is refused, and
// carry_out is defined below (it dispatches every navigator action, including this one).
void carry_out(int act);
static bool fm_recording();   // fm_radio.h, included later

// The update package as the PC may have left it: size and time, 0 = none. One that appeared or
// changed during a session means an update is about to restart the player.
static long long upg_stamp() {
    struct stat st;
    if (::stat("/contents/NW_WM_FW.UPG", &st) != 0) return 0;
    return (long long)st.st_mtime * 1000000007LL ^ ((long long)st.st_size + 1);
}
static long long g_msc_upg = 0;   // as the session began

void enter_usb_msc() {
    if (g_wifi_updating) {
        clog_("usb-msc: an update is being fetched to the drive - not entering");
        const int back = cinder_input(CINDER_BTN_BACK);
        if (back != CINDER_ACT_NONE && back != CINDER_ACT_EXIT_USB_MSC) carry_out(back);
        cinder_toast("Wait for the update to finish");
        return;
    }
    clog_("usb-msc: entering (session log -> /tmp/cinder_msc.log, spliced back on exit)");
    g_msc_upg = upg_stamp();
    // For the PC: Flint's health card reads this line from cinderhome.log once the drive is up.
    // /data is not on the drive, and at 4 MB free it went unseen (AUDIT_2026-10-01 C5, G1.2).
    {
        struct statvfs sv;
        if (statvfs("/data", &sv) == 0) {
            char m[64];
            std::snprintf(m, sizeof m, "status: /data free %llu KB",
                          (unsigned long long)sv.f_bavail * sv.f_frsize / 1024ULL);
            clog_(m);
        }
    }
    // 1) release OUR storage users. Pause is NOT enough: a paused PlayerService keeps the
    //    current track's file open under /contents, which alone makes unmount_msc1 fail EBUSY.
    //    Stop + drop the pinned sequence so the service closes the media file. Called directly
    //    (no guard of its own): this whole
    //    function already runs under carry_out's "enter USB MSC" guard, which covers the IPC.
    set_transport(false);
    cinder_audio_release_sequence();
    media_scan_cancel();   // a scan still running would record the whole library as deleted
    // ...AND CLOSE THE SERVICE-SIDE PLAYER. Dropping our own `g_seq`/`g_nts` handles is not the
    // same thing: MediaStoreService keeps the track file itself OPEN under /contents after a stop,
    // and one open fd there is all it takes for the umount below to fail EBUSY. Measured on device
    // 2026-09-06 with playback stopped and every PCM `closed`:
    //
    //   FD 314 MediaStoreServi -> /contents/MUSIC/.../05 - ... .flac
    //
    // — held indefinitely, so entering USB-MSC failed every time with
    // "/contents will not unmount cleanly (errno=16)" and the on-screen mode simply bounced back.
    //
    // BOTH SIBLING HANDOVERS ALREADY DO THIS and say why. usb-dac: "Pause is NOT enough (same
    // lesson as USB-MSC, one layer down): a paused PlayerService still owns the track. Stop + drop
    // the pinned sequence, then ClosePlayer". fm: "close_player releases it... the same thing the
    // USB-MSC handover does for the same reason." That last line was simply not true — this path
    // was the one place the third step was missing, and both comments cross-referenced it as if it
    // were there.
    //
    // Safe because it is exactly what those two do: playback comes back through the normal play
    // path, which issues a fresh SetTrackSequence, and the exit below re-inits the controller.
    const int msc_cp = cinder_audio_close_player();
    {
        char m[96];
        std::snprintf(m, sizeof m, "usb-msc: released the player so /contents can unmount (ClosePlayer rc=%d)", msc_cp);
        clog_(m);
    }
    (void)chdir("/");
    // 2) move our log fds (1+2 ARE /contents/cinderhome.log via the launcher redirect). A failure
    //    here falls back to /dev/null rather than leaving them on /contents — see redirect_fds; an
    //    fd there is exactly what makes the umount below fail EBUSY.
    if (!redirect_fds(MSC_TMP, O_WRONLY | O_CREAT | O_APPEND))
        clog_("usb-msc: log fds could NOT be moved off /contents — umount will likely fail EBUSY");
    // 3) UNMOUNT /contents FIRST, via the setuid-root helper, THEN flip the gadget. On-device RE
    //    (adb, 2026-07-25) found TWO things: (a) the stock `sys.sony.config=msc` trigger is RACY —
    //    it `start unmount_msc1` (an async fork of `umount /contents`) then IMMEDIATELY writes
    //    lun/file, so the gadget often binds a STILL-MOUNTED block device and the LUN comes up EMPTY
    //    (PC sees a 0-byte reader with NO MEDIUM); and (b) cinder-home runs as uid 100 with an EMPTY
    //    capability set (appmgr strips them), so it CANNOT umount(2) itself (EPERM) — that's why the
    //    earlier in-process umount always failed. Fix: cinder-umount (chmod 4755, owner root) regains
    //    caps on exec and unmounts (verified: a uid-100 caller unmounts /contents rc 0). With
    //    /contents already gone, the trigger's lun bind lands on a FREE device. Retry for a holder.
    // 3) EVERYTHING PRIVILEGED HAPPENS IN cinder-msc, AS ROOT, IN ONE GO.
    //
    // This used to be a sequence of unprivileged steps here, and MEASURED on device 2026-07-28,
    // BOTH of the ones that matter are root-only — cinder-home is uid `system` with an empty
    // capability set, so neither has ever worked:
    //
    //   * Writing the LUN backing file makes the KERNEL open the block device in OUR credentials.
    //     /dev/block/mmcblk0p29 is `brw------- root root`, so it is EACCES and the sysfs write
    //     silently fails. The sysfs node is 0666 system:system, so it LOOKS writable and `echo`
    //     returns 0 regardless. Hence "LUN STILL empty after retries", eighteen times, and a host
    //     that saw a reader with no medium.
    //   * `setprop sys.sony.config msc` is refused for uid system, so the property never left
    //     "adb" and init's msc block never ran at all. The old "init never reported
    //     sys.usb.state=mass_storage,adb" line was reporting precisely that, and it was read as a
    //     timeout to wait out rather than a refusal.
    //
    // Every previous fix here (trigger ordering, the enable-cycle, the exit remount) was aimed
    // downstream of that and could not have worked. As root it binds first time.
    static int rc;
    run_watchdog_only("usb-msc: hand over", 60, []() {   // as in exit_usb_msc
        rc = std::system("/system/vendor/cinder/bin/cinder-msc on");
    });
    if (rc != 0) {
        char m[128];
        std::snprintf(m, sizeof m, "usb-msc: cinder-msc on FAILED rc=%d — not entering", rc);
        clog_(m);
        // NAME THE CULPRIT. The overwhelmingly likely cause is that something still holds an fd
        // under /contents, and rc alone cannot say which process. Our own fds are already off
        // /contents at this point (redirect_fds above), so anything this prints is a genuine third
        // party rather than us. stderr is still the tmpfs log, which gets spliced back below, so
        // the diagnosis survives into cinderhome.log.
        clog_("usb-msc: processes still holding /contents:");
        log_contents_holders();
        // The helper unmounts nothing it cannot hand over, so a failure leaves /contents mounted
        // and the gadget untouched. Put the log back and stay out of MSC rather than sitting in a
        // modal over a handoff that did not happen.
        redirect_fds("/contents/cinderhome.log", O_WRONLY | O_CREAT | O_APPEND);
        std::system("cat /tmp/cinder_msc.log 2>/dev/null; rm -f /tmp/cinder_msc.log 2>/dev/null");
        cinder_audio_init("cinder");   // as exit_usb_msc does: the player was closed on the way in
        cinder_resume_rearm();
        // Not again until the cable comes out: what holds the drive (an FM recording) is still
        // there a second later, and every automatic try stops the music and waits for it.
        g_msc_user_off = true;
        g_msc_off_gone = 0;
        int back = cinder_input(CINDER_BTN_BACK);
        if (back != CINDER_ACT_NONE && back != CINDER_ACT_EXIT_USB_MSC) carry_out(back);
        // Say why: the screen only went back to where it was.
        cinder_toast_key(fm_recording() ? "Stop the FM recording first"
                                        : "USB storage did not start: the drive is busy");
        return;
    }
    clog_("usb-msc: handed over (cinder-msc on)");
    g_msc_active = true;
    g_msc_seen_usb = false;
    g_msc_gone = 0;
    g_msc_was_backed = false;
    g_msc_ejected = 0;
}
