// scrobbler.h — one scrobbler per play, and the rest of that block up to the input and playback glue.
//
// Moved out of main.cpp (2026-12-15); behaviour unchanged. Not self-contained: included once, inside main.cpp's anonymous namespace, at the point where this section used to sit, and relies on everything declared above it there.
#pragma once

// ── ONE SCROBBLER PER PLAY ──────────────────────────────────────────────────────────────────────
// `unknown321/scrobbler` appends to the same `.scrobbler.log` Cinder writes (the rationale is at the
// call in deferred_up). This finds it by its PROCESS, not by its install: `/init.scrobbler.rc` only
// says it was installed, a live process is what writes the log, and someone whose copy is installed
// but not running should still get scrobbles from us. `/proc/<pid>/cmdline` is world-readable, so
// uid system can read a root daemon's argv[0] with no privilege at all. Returns its pid, or 0.
static const char kOtherScrobbler[] = "/system/vendor/unknown321/bin/scrobbler";

static int other_scrobbler_pid() {
    DIR* pd = opendir("/proc");
    if (!pd) return 0;
    int pid = 0;
    struct dirent* pe;
    while (pid == 0 && (pe = readdir(pd))) {
        if (pe->d_name[0] < '1' || pe->d_name[0] > '9') continue;
        char path[288];                               // d_name can be 255 bytes as far as gcc knows
        std::snprintf(path, sizeof path, "/proc/%s/cmdline", pe->d_name);
        FILE* f = std::fopen(path, "r");
        if (!f) continue;
        char argv0[128] = {0};                        // args are NUL-separated: strcmp sees argv[0]
        size_t got = std::fread(argv0, 1, sizeof argv0 - 1, f);
        std::fclose(f);
        if (got > 0 && std::strcmp(argv0, kOtherScrobbler) == 0) pid = std::atoi(pe->d_name);
    }
    closedir(pd);
    return pid;
}

// Open Cinder's scrobbler unless something else already owns the log. `who` prefixes the log line.
static void scrobble_open_ours(const char* who) {
    char m[224];
    // The install option (deploy/components.conf `scrobble`). Machine-written, off the MSC volume;
    // the /contents flag below is the hand-made switch and still works without a reinstall.
    if (::access("/data/cinder/scrobble_off", F_OK) == 0) {
        std::snprintf(m, sizeof m, "%s: scrobble log not selected at install (/data/cinder/scrobble_off)", who);
        clog_(m);
        return;
    }
    if (adv_on("no_scrobble")) {
        std::snprintf(m, sizeof m, "%s: scrobble disabled (/contents/cinder_no_scrobble) — leaving "
                      "the log to the other scrobbler", who);
        clog_(m);
        return;
    }
    if (const int pid = other_scrobbler_pid()) {
        std::snprintf(m, sizeof m, "%s: scrobble — unknown321/scrobbler is running (pid %d) and writes "
                      "the same .scrobbler.log; standing down so each play is logged once", who, pid);
        clog_(m);
        return;
    }
    std::snprintf(m, sizeof m, "%s: cinder_scrobble_open(/contents/.scrobbler.log)", who);
    clog_(m);
    cinder_scrobble_open("/contents/.scrobbler.log", "Cinder NW-A55 0.1");
}

// so a blocking Sony-IPC can't stall the device. Idempotent, one-shot.
void sony_rx_restore_at_boot();   // defined with the receiver, below

#ifdef CINDER_DEV
static void usb_adb_enable_dev();   // with the UsbMgrServiceFw client, below
// Dev channel: put adb on the USB gadget — at boot, and again whenever the gadget has lost it
// (dev_adb_keepalive). Disable, set functions=mass_storage,adb (keep storage so the log/DB stay
// reachable), the MSC+adb composite PID 0B8D, re-enable, THEN start adbd.
static void dev_compose_adb() {
    // In the background: the `sleep 1` below held the render thread, so every dev boot's
    // touchscreen stayed dead a second longer for it, and so did each keepalive re-compose (11-10).
    std::system(
        "( echo 0 > /sys/class/android_usb/android0/enable 2>/dev/null; "
        "echo mass_storage,adb > /sys/class/android_usb/android0/functions 2>/dev/null; "
        "echo 0B8D > /sys/class/android_usb/android0/idProduct 2>/dev/null; "
        // STAY OFF THE BUS LONG ENOUGH FOR THE HOST TO SEE IT. A cable CAN be in here now (the
        // owner's cable_escape_off, and the first boot after an install), and with the two
        // writes 2 ms apart the PC never saw a disconnect: it kept talking to a device that no
        // longer existed, the gadget was never configured again, and adb was gone until the
        // cable was pulled and put back. Kernel log 2026-10-11: disable at 23.405 s, functions
        // re-added at 23.407 s, and no `high-speed config` after it, where the four earlier
        // bounces of the same boot (0.25 s apart or more) each got one.
        "sleep 1; "
        "echo 1 > /sys/class/android_usb/android0/enable 2>/dev/null; "
        "setprop ctl.start adbd 2>/dev/null ) </dev/null >/dev/null 2>&1 &");
}

// Dev channel: CRASH REPORTS. The evidence of a crash is gone two boots later: the launcher keeps
// one old log, and the kernel's tail (/proc/last_kmsg) only survives a warm restart, until the
// next one. A freeze-and-restart at the start of playback (owner, 2026-11-16) left nothing to read.
// So at each start, when something went wrong, copy what a report needs into
// /contents/cinder_reports/<time>-<why>/, where it can be attached from a PC. Two triggers:
//   * the previous boot's log does not end in Cinder's own power off / reboot / update (a
//     restart, a freeze, a flat battery, a held Power key; an `adb reboot` counts too, by design)
//   * this boot's log shows the launcher restarting a crashed cinder-home
// Keeps the newest ten.
static bool dev_copy(const char* src, const std::string& dst, bool kernel_lines_only) {
    FILE* in = std::fopen(src, "r");
    if (!in) return false;
    FILE* out = std::fopen(dst.c_str(), "w");
    if (!out) { std::fclose(in); return false; }
    char line[1024];
    while (std::fgets(line, sizeof line, in)) {
        // last_kmsg is the kernel's RAM log behind a header and unwritten filler bytes: keep the
        // timestamped lines ("[   54.830123] ...") and drop the rest.
        if (kernel_lines_only && !(line[0] == '[' && (line[1] == ' ' || (line[1] >= '0' && line[1] <= '9'))))
            continue;
        std::fputs(line, out);
    }
    std::fclose(in);
    std::fclose(out);
    return true;
}

static void dev_report(const char* why, const char* log) {
    const std::string root = "/contents/cinder_reports";
    char stamp[32];
    const time_t t = std::time(nullptr);
    struct tm tm;
    std::strftime(stamp, sizeof stamp, "%Y%m%d-%H%M%S", localtime_r(&t, &tm));
    const std::string d = root + "/" + stamp + "-" + why;
    if (mkdir(d.c_str(), 0777) != 0) return;
    dev_copy(log, d + "/cinderhome.log", false);
    dev_copy("/proc/last_kmsg", d + "/last_kmsg.txt", true);
    dev_copy("/proc/aed/reboot-reason", d + "/reboot-reason.txt", false);
    // /proc/cmdline is root's; the same boot reason is a property.
    std::system(("dmesg > '" + d + "/dmesg.txt' 2>/dev/null; echo \"bootreason=$(getprop ro.boot.bootreason)\" >> '" +
                 d + "/reboot-reason.txt'").c_str());
    // Newest ten: the names start with the time, so they sort oldest first. A report is one folder of
    // plain files; anything else here (a computer can write to this drive) is left alone.
    std::vector<std::string> all;
    if (DIR* dir = opendir(root.c_str())) {
        while (dirent* e = readdir(dir))
            if (e->d_name[0] == '2') all.push_back(e->d_name);
        closedir(dir);
    }
    std::sort(all.begin(), all.end());
    for (size_t i = 0; i + 10 < all.size(); i++) {
        const std::string old = root + "/" + all[i];
        if (DIR* dir = opendir(old.c_str())) {
            while (dirent* e = readdir(dir)) ::unlink((old + "/" + e->d_name).c_str());
            closedir(dir);
        }
        ::rmdir(old.c_str());
    }
    sync();
    clog_(("report: saved " + d).c_str());
}

static bool dev_file_has(const char* path, const char* needle, long tail_bytes) {
    FILE* f = std::fopen(path, "r");
    if (!f) return false;
    if (tail_bytes > 0 && std::fseek(f, -tail_bytes, SEEK_END) != 0) std::rewind(f);
    std::string s;
    char buf[4096];
    size_t n;
    while ((n = std::fread(buf, 1, sizeof buf, f)) > 0) s.append(buf, n);
    std::fclose(f);
    return s.find(needle) != std::string::npos;
}

static void* dev_crash_report_thread(void*) {
    // /contents is unreadable for a few seconds of every boot (the USB storage bind): wait for it.
    const std::string root = "/contents/cinder_reports";
    for (int i = 0; i < 60 && mkdir(root.c_str(), 0777) != 0 && errno != EEXIST; i++) sleep(1);
    if (dev_file_has("/contents/cinderhome.log", "cinder-home CRASHED rc=", 0))
        dev_report("app-crash", "/contents/cinderhome.log");
    // The previous boot, once: the launcher restarting a crashed app runs this again in the same
    // boot, so remember which old log has been looked at.
    struct stat st;
    const char* prev = "/contents/cinderhome.log.1";
    if (stat(prev, &st) != 0) return nullptr;
    char key[64];
    std::snprintf(key, sizeof key, "%lld %ld\n", (long long)st.st_size, (long)st.st_mtime);
    const std::string seen = root + "/.seen";
    if (dev_file_has(seen.c_str(), key, 0)) return nullptr;
    if (FILE* f = std::fopen(seen.c_str(), "w")) { std::fputs(key, f); std::fclose(f); }
    if (!dev_file_has(prev, "exec cinder-power", 4096))
        dev_report(access("/proc/last_kmsg", R_OK) == 0 ? "restart" : "power-loss", prev);
    return nullptr;
}
#endif

// Transport state. This is our INTENT (the last play/pause we sent); poll_now_playing replaces it
// with the service's own view once the grace window below has passed. Both are needed: the intent
// keeps the glyph correct immediately after a press, and the service's view is how a track ending
// or PlayerService pausing itself reaches the UI.
static bool g_playing = true;

// The part of bring-up only playback needs: once the touchscreen has been open 1.5 s with no touch,
// or just before the first action that does anything (carry_out), whichever comes first. Moving
// between screens never waits for it; a first press of play waits the 1.1 s instead of every tap.
static bool g_post_up_done = false;
static void post_up() {
    if (g_post_up_done) return;
    g_post_up_done = true;
    const long long t0 = now_ms();
    const int art_ms = cinder_art_cache_start();   // the covers the boot open left (-1: none)
    fx_cache_drop();   // boot: nothing is known about what the stock player left behind
    run_guarded("post_up: apply EQ", 6, apply_eq_fn);
    run_guarded("post_up: apply sound chain", 6, apply_sound_fn);
    // The whole chain has just been asserted for whichever sound profile the UI came up with, so a
    // profile switch noted before this point (render_up reconciling the USB-DAC toggle with the
    // gadget) has nothing left to apply. Collect it, or it would fire as a spurious re-apply on
    // the first unrelated route report.
    (void)cinder_take_profile_apply();
    // The DAC EQ is a table the boot script reloads flat on every boot, so a saved EQ has to be
    // put back every boot too. A flat one costs nothing: apply_dac_eq skips the helper for it.
    run_watchdog_only("post_up: apply DAC EQ", 6, apply_dac_eq);
    // Real storage usage for Settings (statvfs — read-only, no Sony service). GUARD_LOCAL: it can
    // block on a wedged mount, so it wants a watchdog, but it holds no lock and owns no child, so
    // abandoning it costs nothing and must not take Sony IPC down with it. ("guarded for parity"
    // is what this said before, and parity with the IPC guard was exactly the bug.)
    run_guarded_local("post_up: report storage", 6, report_storage);
    char m[128];
    std::snprintf(m, sizeof m, "post_up: covers %d ms, then sound chain + storage, %lld ms in all (touch already open)",
                  art_ms, now_ms() - t0);
    clog_(m);
}

void deferred_up() {
    if (g_deferred_done) return;
    // First, and exactly once: this depends on nothing below it and costs one thread that
    // spends its life blocked in read(). Starting it here rather than after the prerequisites
    // means a boot whose DB or PlayerService never comes up still answers the fb handshake.
    static bool fbsync_started = false;
    if (!fbsync_started) { fbsync_started = true; fbsync::start(); }
    const long long retry_now = now_ms();
    // A background library build that has just finished is not a retry: go on at once.
    const bool lib_done = g_lib_thread_started && !g_lib_pending;
    if (!lib_done && retry_now - g_deferred_retry_ms < 1000) return;
    g_deferred_retry_ms = retry_now;
    // A transient mount or PlayerService race must not permanently leave the app without a
    // library or playback. Retry only the failed prerequisite, paced at 1 Hz; successful stages
    // stay complete and are never repeated.
    if (!g_db_ready) {
        // BACK-OFF, not a flat 1 Hz. MEASURED on device 2026-08-26 (checklist 2D.2): with
        // /db/MTPDB.dat renamed away, this stage attempted an sqlite open against a missing file
        // once a second for the life of the boot, and the log grew 61 KB in ten minutes — every
        // line an fflush to vfat. (The shell's own "will retry" line was already throttled; the
        // print came from cinder-ffi one layer down, which is now latched too.)
        //
        // A database that is not there at second 60 is not going to appear at second 61. The case
        // this retry exists for is a transient mount losing a race during bring-up, and that
        // resolves within the first seconds — which the early, still-fast attempts cover. So the
        // interval doubles from 1 s to a 30 s ceiling and resets on success.
        //
        // Widening it cannot make a real sync take longer to appear: a USB-MSC round trip reopens
        // the library through exit_usb_msc, and the library-change watcher reloads it — neither
        // goes through this path.
        static long long db_next_ms = 0;
        static long db_every_ms = 1000;
        if (retry_now < db_next_ms) return;

        // REVERTED 2026-09-04: THIS RAN ON A BACKGROUND THREAD AND IT DID NOT WORK ON THIS DEVICE.
        // The idea was sound — the ~4.8 s library build is the boot dead time, and cinder_db_open
        // was reworked (lib.rs) to build without holding cinder-ffi's state lock so it COULD run
        // off this thread. What defeats it is the hardware: the hotplug governor takes cpu1
        // offline, so `/sys/devices/system/cpu/online` reads `0` and there is exactly ONE core. A
        // concurrent build does not run "in the background" there; it contends with the render and
        // present threads for the whole machine. Measured: about five render-loop iterations across
        // the entire build, even with the worker niced to 10.
        //
        // The user-visible result was the boot animation's last frame left sitting in the middle of
        // an otherwise-drawn Cinder Home for seconds, because the animation died just after our
        // first paint and nothing repainted over it until the build finished. It also caused a
        // worse failure on the way: letting the loop run early meant `loop: BT route poll` issued a
        // Sony IPC before hagodaemon was ready, the guard unwound out of it, and audio and
        // Bluetooth were dead for the rest of that boot.
        //
        // So the build is synchronous BY DEFAULT and the dead time is back by default. The threaded
        // path is kept behind /contents/cinder_async_library (above) rather than deleted, because
        // both of its failure modes now have fixes. Doing it properly without the flag needs the
        // paint to make progress while the build runs, which on one core means slicing the build
        // itself rather than threading it.
        // OPT-IN: /contents/cinder_async_library builds on a worker thread instead of here.
        //
        // WHY IT IS NOT THE DEFAULT. It was, briefly, and it broke two things on this hardware. The
        // hotplug governor takes cpu1 offline (`/sys/devices/system/cpu/online` reads `0`), so a
        // concurrent build contends with the render and present threads for the only core: about
        // five render-loop iterations across the whole 4.8 s build, even niced. The boot animation's
        // last frame was then left in the middle of an otherwise-drawn Cinder Home until the build
        // finished, and letting the loop run early also put a Sony IPC (`loop: BT route poll`) in
        // front of a hagodaemon that was not ready — the guard unwound out of it and audio and
        // Bluetooth were dead for the rest of that boot.
        //
        // BOTH OF THOSE NOW HAVE FIXES. The IPC section of the loop is gated on bring-up having
        // actually finished, not on the loop merely being allowed to run. And the present path went
        // from a 4.6 MB full-page blit to changed-rows-only, which is the most likely reason the
        // render thread was blocking rather than merely descheduled. So this may well work now —
        // but it cost two bad boots on a device the user is holding, and the burden of proof is on
        // it. Kept, off, and one file away.
        // The cover cache waits for post_up (cinder_art_cache_start): 0.46 s of reading
        // thumbnails that used to stand before the touchscreen (11-10).
        static bool art_deferred = false;
        if (!art_deferred) { art_deferred = true; cinder_art_cache_defer(); }
        //
        // THE THIRD HAZARD, found 11-30 by reading (never hit, the flag stayed off): while the
        // worker ran, the frame loop fell through and called bring-up settled, so post_up() (EQ and
        // sound chain: Sony IPC) ran 1.5 s after the input nodes opened, before PlayerService was
        // connected. Now the loop paints and waits, nothing more: input and every Sony call come
        // when they came before. v0.5 does this by default (its build reads no UI state and the
        // snapshot swaps in one step); v0.4 still only with the flag.
        static int async_lib = -1;
#ifdef CINDER_APP5
        if (async_lib < 0) async_lib = adv_on("no_async_library") ? 0 : 1;
#else
        if (async_lib < 0) async_lib = adv_on("async_library") ? 1 : 0;
#endif
        if (async_lib) {
            if (!g_lib_thread_started) {
                g_lib_thread_started = true;
                g_lib_started_ms = retry_now;
                g_lib_pending = true;
                g_deferred_rc = -1;
                pthread_attr_t at;
                pthread_attr_init(&at);
                pthread_attr_setdetachstate(&at, PTHREAD_CREATE_DETACHED);
                pthread_t th;
                const bool spawned = pthread_create(&th, &at, lib_open_thread, nullptr) == 0;
                pthread_attr_destroy(&at);
                if (spawned) {
                    static bool said = false;
                    if (!said) { said = true; clog_("deferred_up: cinder_db_open + build library (background thread)"); }
                    return;
                }
                g_lib_pending = false;
                clog_("deferred_up: library thread would not start — building inline");
            }
            if (g_lib_pending) return;
            g_lib_thread_started = false;
            g_lib_tried = true;
            if (g_deferred_rc != 0) goto db_failed;
            goto db_ok;
        }
        g_deferred_rc = -1;
        // WATCHDOG ONLY, and 45 s rather than 25. cinder_db_open is long, and a siglongjmp out of
        // it would leave cinder-ffi's mutex locked with no owner for the life of the process. The
        // retry ladder below is unaffected: it is driven by the RETURN CODE (a missing /contents
        // returns non-zero promptly), not by the timeout.
        run_watchdog_only("deferred_up: cinder_db_open + build library", 45,
                    []() { g_deferred_rc = db_open_guarded(DB_LIVE); });
    db_failed:
        if (g_deferred_rc != 0) {
            static RetryLog rl_DB = {0, 0};
            retry_log(rl_DB, "deferred_up: DB unavailable — will retry");
            db_every_ms = db_every_ms < 30000 ? db_every_ms * 2 : 30000;
            if (db_every_ms > 30000) db_every_ms = 30000;
            db_next_ms = retry_now + db_every_ms;
            return;
        }
    db_ok:
        db_every_ms = 1000;
        db_next_ms = 0;
        if (adv_on("own_index")) cinder_index_scan();   // catch what changed while the player was off (Phase 2)
        g_db_ready = true;
    }
    // Bring back what was playing when the device was last powered off — the sequence, the user's
    // own queued picks and the position inside the track. Must follow the DB open: the files hold
    // object ids and the rows come from the library. Pure file IO + id lookups (no Sony service is
    // touched and nothing starts playing), but guarded anyway because it runs during bring-up and
    // a corrupt file must not be able to cost the user their Home app.
    //
    // /data/cinder, NOT /contents: the resume files are machine-written, they change while the PC
    // holds the MSC volume, and /contents is unmounted for the whole of that.
    if (!g_resume_ready) {
        run_guarded("deferred_up: restore playback context", 10, []() {
            int rr = cinder_resume_load("/data/cinder/queue.conf", "/data/cinder/resume.conf");
            clog_(rr == 1 ? "deferred_up: resume — context restored (plays on the first press)"
                          : "deferred_up: resume — nothing saved");
            // g_playing starts `true` and nothing corrects it before the first press on a boot
            // with nothing playing, so ▶ toggled it to a Pause and only the SECOND press reached
            // the resume below (seen 2026-11-01: one tap, a ChangePlayState, silence). The UI
            // already shows ▷ here; the intent agrees with it now.
            if (rr == 1) g_playing = false;
        });
        // LIBRARY SEARCH is an opt-in component with no binary of its own: the installer leaves
        // /data/cinder/search_on (machine-written state, off the MSC volume) and this turns the
        // Library header's button on. No flag = off, the default.
        if (FILE* sf = std::fopen("/data/cinder/search_on", "r")) {
            std::fclose(sf);
            cinder_set_search_enabled(1);
            clog_("deferred_up: library search enabled (/data/cinder/search_on)");
        }
        // SENSME CHANNELS, the same shape: an opt-in component with no binary of its own. The
        // channel data is read from Sony's store at every library open whether or not this flag is
        // there (it is one query); the flag decides whether the Menu offers the screen. No flag =
        // off, the default, because a library nobody has analysed on a PC has nothing to show.
        if (FILE* sf = std::fopen("/data/cinder/sensme_on", "r")) {
            std::fclose(sf);
            cinder_set_sensme_enabled(1);
            clog_("deferred_up: sensme channels enabled (/data/cinder/sensme_on)");
        }
        // TRACK PREVIEWS, the same shape again: the flag only decides whether the Menu offers the
        // Preview row. No flag = off, the default, while it is new.
        if (FILE* pf = std::fopen("/data/cinder/preview_on", "r")) {
            std::fclose(pf);
            cinder_set_preview_enabled(1);
            clog_("deferred_up: track previews enabled (/data/cinder/preview_on)");
        }
        // ESCAPE HATCH, BECAUSE THIS DEVICE CAN HAVE TWO SCROBBLERS. `unknown321/scrobbler`
        // installs as a BOOT SERVICE (`/init.scrobbler.rc`, imported by `/init.rc`) and writes
        // `/data/mnt/internal/.scrobbler.log` — which is the same file as
        // `/contents/.scrobbler.log`, the same volume by another mount path. With both running,
        // one play is written twice and the upload produces duplicate scrobbles. Confirmed on
        // device 2026-09-06: pid 291 `/system/vendor/unknown321/bin/scrobbler` alive alongside us,
        // both logs identical in size and mtime.
        //
        // THE BETTER FIX IS THEIR UNINSTALLER, not this flag: it removes a whole process and its
        // wakeups, where this only silences ours. `nw-a50.uninstaller.tar.gz` from
        // github.com/unknown321/scrobbler/releases (v1.0.6.4) is a .UPG whose script was read
        // before recommending it — it is surgical and cannot touch Cinder:
        //
        //   rm -f /system/vendor/unknown321//bin/scrobbler
        //   sed -i "/import init.scrobbler.rc/d" <initrd>/init.rc
        //   rm -f <initrd>/init.scrobbler.rc
        //
        // No `rm -rf` of the shared vendor directory (which also holds cinder-home, the setuid
        // helpers and the launcher), and Cinder has no init.rc hook to lose — appmgr launches it
        // (`hagodaemon appmgrservice sub_sm` -> cinderhome-launch.sh), not init.
        //
        // For a user who keeps their scrobbler, ours has to be the one that yields: theirs lives in
        // the boot image and stopping it needs root (`ctl.stop` is refused for uid system, the same
        // refusal the USB-MSC path documents).
        //
        // AND IT YIELDS ON ITS OWN NOW, rather than waiting for somebody to create a flag file. A
        // flag only helps a user who has already noticed duplicates on Last.fm, traced them to two
        // writers and found this comment — and the reference device itself ran both for a week
        // after the note above was written (2026-09-13: pid 321 alongside cinder-home, no flag).
        // `scrobble_open_ours` holds the rule; the flag still silences Cinder unconditionally.
        scrobble_open_ours("deferred_up");
        g_resume_ready = true;
    }
    // THE FRAMEWORK PUMP — must come BEFORE cinder_audio_init. Sony's PlayerService client is
    // asynchronous: replies are dispatched by pst::core::Framework's event looper. Nothing drove
    // it (easel's pump never fires for our non-Qt CuiAppModule — see the render-driver note
    // above), so until 2026-07-27 every PlayerService call returned uninitialised stack and
    // playback silently did nothing. Safe to call here and not earlier: app.run() has already
    // constructed easel::Framework (which calls StartForApplication) by the time OnForeground
    // fires, and deferred_up runs after that — GetReference() on an unstarted Framework segfaults.
    if (!g_audio_pump_started) {
        clog_("deferred_up: cinder_audio_pump_start (pst::core::Framework event looper)");
        if (run_guarded("deferred_up: audio pump start", 8,
                        []() { cinder_audio_pump_start(20); }) != 0) {
            static RetryLog rl_pump = {0, 0};
            retry_log(rl_pump, "deferred_up: audio pump unavailable — will retry");
            return;
        }
        g_audio_pump_started = true;
    }
    if (!g_audio_ready) {
        g_deferred_rc = -1;
        run_guarded("deferred_up: cinder_audio_init (PlayerService connect)", 12,
                    []() { g_deferred_rc = cinder_audio_init("cinder"); });
        if (g_deferred_rc != 0) {
            static RetryLog rl_audio = {0, 0};
            retry_log(rl_audio, "deferred_up: audio unavailable — will retry");
            return;
        }
        g_audio_ready = true;
        // Cinder's own playback engine for all-FLAC queues (docs/PLAN_hardware_first.md, Phase 3):
        // opt-in while it is new, `own_engine` in /contents/cinder_advanced.conf.
        cinder_audio_engine_enable(adv_on("own_engine") ? 1 : 0);
        {
            char v[16];
            if (adv_value("crossfade", v, sizeof v)) cinder_audio_engine_crossfade(std::atoi(v) * 1000);
        }
    }
    // Sync the Settings "Battery care" toggle to the device's real Itawari state (guarded — the
    // PowerMgrServiceClient ctor connects to the power service). Unavailable (-1) leaves the UI default.
    //
    // The VALUE goes in the log, not just the fact that it was read. Without it the log said
    // "read battery care state" and nothing else, so the only way to find out whether Sony's 90%
    // charge cap was actually on was to walk over and look at the screen — and this is exactly the
    // setting you reach for when a battery is behaving oddly.
    run_guarded("deferred_up: read battery care state", 8, []() {
        const int care = cinder_power_get_battery_care();
        cinder_set_battery_care(care);
        char m[96];
        std::snprintf(m, sizeof m, "power: battery care (Itawari 90%% cap) is %s",
                      care > 0 ? "ON" : care == 0 ? "OFF" : "UNAVAILABLE (power service unreachable)");
        clog_(m);
    });
    // Stop a USB cable taking the microSD card away.
    //
    // Sony's storage manager exports removable storage to the PC on ANY USB connection — a charger
    // included. Internal storage is exempt, which is why /contents and adb survive a cable, but the
    // card is not: it is unmounted and handed to the mass-storage gadget. If the media scanner is
    // partway through indexing the card when that happens, the partial index is thrown away.
    // Measured 2026-09-03 on the reference device: the scan had reached 637 of the card's 1130
    // tracks (its checkpoint was still in /db/MTPDB.dat.scanning2) and MTPDB.dat came back with
    // ZERO external rows — a third of the library simply absent, and absent again after every
    // reconnect, because each one restarts the scan from the beginning. A COMPLETED index does
    // survive the unmount, so this only bites while a scan is in flight — which is exactly the
    // state a new card, or a card that has just gained music, is in.
    //
    // Nothing is lost by turning it off. Deliberate USB transfer still works: Settings ▸ USB mode
    // goes through init (sys.sony.config), not through StorageMgr. What goes away is the automatic
    // handover on any cable.
    //
    // THIS RE-APPLY IS LOAD-BEARING. Sony's service does write the value to DmpConfig
    // (FNC_MSC_AUTOEXPORT) and does read it back in Start(), so it looks persistent in the
    // disassembly — but measured after a reboot on 2026-09-03 it was back ON. (That reboot was a
    // panic, so an unflushed NVP write is the likely cause and the clean case is unverified.)
    // Either way the setting cannot be trusted to survive, and neither can a factory reset or a
    // trip through stock firmware. The symptom when it comes back is "some albums vanished", which
    // nobody would connect to a USB cable, so pay the two IPC calls every boot.
    run_guarded("deferred_up: keep SD card mounted on USB", 8, []() {
        const int on = cinder_storage_get_auto_export();
        if (on < 0) {
            clog_("storage: auto-export state UNAVAILABLE (storage service unreachable) — "
                  "the card may still be taken away by a USB cable");
            return;
        }
        if (on == 0) {
            clog_("storage: USB auto-export already off — the SD card stays mounted on a cable");
            return;
        }
        const int rc = cinder_storage_set_auto_export(0);
        clog_(rc == 0 ? "storage: USB auto-export was ON; turned OFF so a cable can no longer "
                        "unmount the SD card mid-scan"
                      : "storage: USB auto-export is ON and could NOT be turned off — a cable can "
                        "still interrupt an SD card scan");
    });
    // Same treatment for the Bluetooth switch: sync it to the RADIO's real state instead of letting
    // it default to on. Statuses are 2 (on, idle) and 3 (connected) for a live radio; 7 is OFF and 0
    // reads as unknown. Anything that is not 2 or 3 reads as off, so the switch never claims a radio
    // that is not actually up. Deferred, not in render_up, because this is Sony IPC and needs the
    // framework pump started just above.
    run_guarded("deferred_up: read Bluetooth radio state", 8,
                []() {
                    // Restore the radio if the user left it on — but only FLAG it here.
                    //
                    // deferred_up() runs ON THE RENDER THREAD, and powering the radio sets off a
                    // cascade (link listener, volume listener, volume resync, re-apply EQ, re-apply
                    // sound) that on 2026-08-26 hung the render thread outright: the log stopped
                    // dead mid-cascade and the device went to a black screen. So nothing touches
                    // the radio from in here. The frame loop does it once, after bring-up, with the
                    // single cheapest call that exists.
                    //
                    // Only when the file actually CARRIED a bt_on: the in-app default is ON, so
                    // trusting cinder_get_bt_on() with no saved key would power the radio up on
                    // every boot for someone who deliberately keeps Bluetooth off.
                    int st = bt_status();
                    if (g_bt_on_restored && cinder_get_bt_on() != 0 && !bt_radio_up(st))
                        g_bt_restore_pending = true;
                    cinder_set_bt_on(bt_radio_up(st) ? 1 : 0);
                    // Same read decides where the volume rocker points, so headphones that were
                    // already connected at launch get the rocker from the very first press.
                    refresh_bt_route();
                    // …and names whatever is already linked, so the Bluetooth screen is correct on
                    // first open rather than after the first 3 s poll.
                    refresh_bt_connected();
                    // SEED THE PAIRING TABLE. Not for the Devices screen — that reads it on entry
                    // — but for `bt_reconnect_tick`, which bails on `g_bt_paired.empty()` and so
                    // did NOTHING for the whole boot: no RequestLastDeviceConnection, and no
                    // RequestStartConnectWait either, which is the call that lets the headphones'
                    // OWN power-on page land. Nothing else populated it at startup, so after a
                    // reboot the player neither reached for the headphones nor accepted them
                    // reaching for it until the user happened to open Settings ▸ Bluetooth ▸
                    // Devices. Reported 2026-08-23 as "bluetooth not connecting to WH-XM4".
                    //
                    // Reading it here is the whole fix: with a non-empty table the 1 Hz tick sees
                    // "radio up, nothing linked, something paired", arms the radio's own retry and
                    // the connect-wait on its first pass, and runs the backoff ladder after that.
                    refresh_bt_paired();
                    // REGISTER THE RADIO'S LISTENER NOW. Its only call site was `apply_bt_scan`,
                    // so on a boot where nobody opened Devices and started a scan the listener was
                    // never registered at all — and it is what sets `g_bt_state_dirty` from
                    // OnNotifyBtStatus / OnNotifyAclStateChanged / OnNotifyDisconnectEnd. The
                    // render loop's "the radio NOW TELLS US, so the poll is a safety net rather
                    // than the mechanism" fast path was therefore dead in the ordinary case, and
                    // every link change waited out the 3 s (or 15 s) poll instead. Registration is
                    // idempotent and permanent by design — see bt_listener_register.
                    bt_listener_register();
                    char m[96];
                    std::snprintf(m, sizeof m, "deferred_up: BT radio status=%d -> switch %s",
                                  st, bt_radio_up(st) ? "ON" : "OFF");
                    clog_(m);
                });
    // Back from Sony's receiver (Receiver page ▸ Use Sony's receiver)? Put stock's stored function
    // and the FuncMode back. A file test and nothing else unless that flag is there.
    sony_rx_restore_at_boot();
    // Push the saved codec preference at the radio too. Same reasoning as the EQ re-apply below: a
    // preference that only lives in a file is a preference the hardware never hears about.
    run_guarded("deferred_up: apply saved BT codec", 6, apply_bt_codec);
    // Same for "Use Enhanced Mode" — the radio boots with whatever stock last left, and a stale OFF
    // makes every absolute-volume call a silent no-op (see bt_apply_enhanced_mode).
    run_guarded("deferred_up: apply saved BT enhanced mode", 6,
                []() { bt_apply_enhanced_mode("boot"); });
    // Push the UI's EQ + sound chain at the DSP. UNCONDITIONALLY — this is a RECONCILE, not a
    // restore, and the difference is the bug.
    //
    // It used to be `if (g_settings_loaded)`, reasoning "no point pushing defaults on a fresh
    // install". But the DSP is not ours and does not boot empty: it holds whatever the stock player
    // last left in it. With no settings file Cinder would draw its own defaults — every effect off —
    // and never send a single call, so the screen said one thing and the hardware did another, for
    // the whole session. That is the same class of defect as the codec preference that only ever
    // reached a conf file, and as the BT switch that never called SetRfOnOff.
    //
    // And `g_settings_loaded` is false more often than "fresh install" suggests. It is set by
    // reading /contents/cinder_settings.conf in `render_up` — and /contents is vfat, is handed
    // wholesale to the PC for USB-MSC, and this file's own comments call it "both corruptible and
    // periodically absent". One unreadable boot and the DSP is never reconciled.
    //
    // Two of the calls inside are not user preferences at all, which is what makes the gate
    // indefensible rather than merely wasteful — apply_sound_fn's own comments say so:
    //   * `SetSelectUsingEq` — the device sits on 1 (the SIX-band, which Cinder does not expose),
    //     so without this call every band the EQ screen writes is stored by the service and never
    //     put in the path. That is the exact bug the selector was added to kill.
    //   * `SetBtAudioSoundEffect(1)` — project goal #7. Without it the chain over A2DP is whatever
    //     the stock player last left the flag at.
    // Both are assertions about somebody else's state, and neither has anything to do with whether
    // we found a file.
    // The EQ, the sound chain, the DAC EQ and the storage figures are applied by post_up, after
    // the touchscreen opens: 1.1 s, nearly all of it Sony's effect service answering its first
    // call, that used to keep the screen dead (11-10). Nothing is playing yet ("plays on the first
    // press"), and carry_out runs post_up before any action, so the chain is in place before
    // anything can be played.
    if (g_settings_loaded || cinder_get_repeat_one()) {   // v0.5 answers 2, not 1, and keeps repeat
        // This one IS a restore: repeat-one is sticky inside the audio shim and applied to every
        // sequence it builds, so pushing the restored value once here is enough — nothing is
        // playing yet at this point. With no file there is nothing to restore.
        run_guarded("deferred_up: re-apply saved repeat", 4,
                    []() { cinder_audio_set_repeat_one(cinder_get_repeat_one()); });
    }
    // Volume at boot, stock-style: a PERSISTED level wins (restore it to the hardware — fixes the
    // "boots near-mute at hw level 1" failure); otherwise seed the UI from the mixer, and if that
    // reads back effectively mute (< 5/120 — the boot-default case, not a deliberate user 0),
    // apply the UI's modest audible default instead.
    if (g_volume_restored) {
        run_guarded("deferred_up: restore saved volume to hw", 6, apply_volume);
    } else {
        run_guarded("deferred_up: sync volume from hw", 6, sync_volume_from_hw);
        if (cinder_get_volume() < 5) {
            cinder_set_volume(15);
            run_guarded("deferred_up: apply default volume (hw was mute)", 6, apply_volume);
        }
    }
    // Publish the device-wide BT codec preference file (consumed by normal BT + the LDAC bridge), so
    // it reflects the persisted choice from first boot. Pure file IO; safe to call unguarded.
    write_bt_pref();
#ifdef CINDER_DEV
    // The DB copy and the discovery dump run at the first dark screen instead (dev_diagnostics):
    // here they held the touchscreen dead for 1.3 s of every dev boot (11-10).
    // DEV CHANNEL ONLY (build.sh dev): best-effort enable adb for push-and-run iteration. Guarded,
    // so a failure is harmless — the player runs exactly like stable, just without adb. Touches NO
    // boot-critical files.
    //
    // CORRECTED 2026-07-25 (from the on-device discovery dump): the previous approach only did
    // `setprop ctl.start adbd`, on the assumption that "the boot-default gadget already carries the
    // adb function." The discovery dump DISPROVED that — at normal boot the gadget reads
    // `functions=mass_storage` (NO adb interface), so adbd ran but the PC never saw an adb device.
    // Fix: COMPOSE adb into the android_usb gadget ourselves (the same sysfs pattern the MSC path
    // uses below): disable, set functions=mass_storage,adb (keep storage so the log/DB stay
    // reachable), set the MSC+adb composite PID 0B8D, re-enable, THEN start adbd. Still fully
    // guarded + best-effort.
    clog_("deferred_up: DEV channel — composing adb into the USB gadget + starting adbd (guarded)");
    run_watchdog_only("deferred_up: enable adb (dev)", 10, []() {   // system(), see above
        dev_compose_adb();
        // Verification snapshot ~3 s later, straight into cinderhome.log: service state per init,
        // the live process, and the gadget functions (now expected to read `mass_storage,adb`).
        // One log pull answers "is adb enumerated, or is it just the Windows driver?" (docs/adb_setup.md).
        // In the background: waiting for it here held the touchscreen dead for 3 s of every dev
        // boot (11-10).
        std::system("(sleep 3; echo \"[cinder-home] adb: init.svc.adbd=$(getprop init.svc.adbd) "
                    "proc=$(ps | grep -c '[a]dbd') "
                    "functions=$(cat /sys/class/android_usb/android0/functions 2>/dev/null) "
                    "idProduct=$(cat /sys/class/android_usb/android0/idProduct 2>/dev/null) "
                    "state=$(getprop sys.usb.state)\") &");
    });
    // And tell Sony's USB manager, so its own cable and resume handling keeps adb (see
    // usb_adb_enable_dev). dev_adb_keepalive stays as the backstop.
    run_guarded("deferred_up: Sony USB manager adb flag (dev)", 6, usb_adb_enable_dev);
    {
        pthread_t th;
        pthread_attr_t at;
        pthread_attr_init(&at);
        pthread_attr_setdetachstate(&at, PTHREAD_CREATE_DETACHED);
        if (pthread_create(&th, &at, dev_crash_report_thread, nullptr) != 0)
            clog_("report: pthread_create FAILED");
        pthread_attr_destroy(&at);
    }
#endif
    // The real-spectrum visualiser is NOT started here any more. It is now started ON DEMAND (see
    // viz_analyzer_tick in the pump) only while its output is actually on screen, which keeps a
    // Sony-service connect off the boot path entirely — by the time it can run, the app has already
    // painted and cleared the bad-boot counter.
    g_deferred_done = true;
    // Same frame the old `if (g_deferred_done)` gate would have flipped, so a healthy boot starts
    // input and the full loop at exactly the moment it always did.
    g_bringup_settled = true;
    g_healthy_since = now_ms();
    clog_("deferred_up: DONE");
}

// Clear the launcher's bad-boot counter once this boot is proven good. The launcher only
// INCREMENTS the counter; only we reset it, so a hang (which never reaches here) leaves it
// climbing → auto-revert.
//
// HEALTH BAR = "first frame painted, and still alive N seconds later" — deliberately NOT
// "deferred_up() finished". Rationale (2026-07-26): the counter exists to catch a boot that
// WEDGES — one that never satisfies appmgr's foreground handshake or never paints, leaving a
// black screen with no adb and no way in. Once a frame is on the glass the device is usable and
// recoverable, which is exactly the condition the safety net cares about. deferred_up() is
// FEATURE init (DB + PlayerService + battery + EQ + storage + volume, and on dev additionally
// the MTPDB copy, discovery dump and adb-enable); its guarded budgets sum to ~69 s on stable and
// ~104 s more on dev, so gating the reset behind it meant a perfectly healthy boot could stay
// "unproven" for over two minutes. Any reboot inside that window left the counter set, and with
// MAXBAD=2 the very next boot latched cinderhome_off PERMANENTLY (the launcher checks that flag
// before it counts, and nothing running ever clears it) → every subsequent boot ran stock until
// the flags were cleared by hand over USB-MSC. That is precisely what happened during the GPU
// work: three quick staged reboots put the device into a permanent stock-boot state.
// The counter moved from /contents to /data on 2026-07-26. /contents is vfat AND is the partition
// handed to the PC for USB-MSC, so it is both corruptible and periodically absent — when it failed
// to mount, this write went nowhere, the launcher's increment went nowhere too, and the device
// looped on the boot logo with the safety net silently disabled. /data is ext4 and USB-MSC never
// touches it. The path MUST stay in step with $BOOTCOUNT in deploy/install_cinderhome.sh.
// Ten healthy minutes end a crash streak (record_crash). Ticked from the same place as the reset
// above, and it keeps ticking after it: the reset is a one-shot, this is not.
void clear_crash_streak_maybe() {
    static bool done = false;
    if (done || !g_counter_reset || g_first_paint_at == 0) return;
    if (now_ms() - g_first_paint_at < 600000) return;
    ::unlink(CRASH_STREAK);
    done = true;
}

void mark_healthy_maybe() {
    clear_crash_streak_maybe();
    // A frame alone is not proof any more: it paints before Sony's framework is up.
    if (g_counter_reset || g_first_paint_at == 0 || !g_foreground) return;
    if (now_ms() - g_first_paint_at >= 8000) {
        FILE* f = std::fopen("/data/cinder/bootcount", "w");
        if (!f) {
            // KEEP RETRYING, BUT STOP TALKING ABOUT IT. This is reached from the ~1 Hz
            // housekeeping tick, and the retry is deliberate — /data can mount after we paint. The
            // logging was not: every failure wrote a line to /contents/cinderhome.log and fflush'ed
            // it, so a device where this path never opens spent 86,400 flushed writes a day saying
            // the same thing. Measured off-device over six virtual hours (cinder-home/harness):
            // 21,594 of the log's 21,700 lines were this one sentence.
            //
            // Two lines instead. The first carries errno, which is the whole diagnosis — ENOENT is
            // "/data is not mounted", EROFS is "it is, read-only". The second fires once, a minute
            // in, and says what the failure actually COSTS: with the counter uncleared the launcher
            // treats this boot as bad and will auto-revert. That is the sentence someone reading
            // this log needs, and it was buried in eighty thousand copies of the first one.
            static int fails = 0;
            if (fails == 0)
                clog_(("healthy: FAILED to open /data/cinder/bootcount, errno=" +
                       std::to_string(errno) + " — will keep retrying, quietly").c_str());
            else if (fails == 60)
                clog_("healthy: bootcount STILL unwritable after 60 tries — this boot will not be "
                      "marked good, so the launcher will auto-revert to stock");
            if (fails < 1000000) fails++;
            return;   // retry next tick
        }
        std::fputc('0', f);
        std::fclose(f);
        ::sync();
        g_counter_reset = true;
        clog_("healthy: bad-boot counter cleared");
        hago_note_healthy();
        // The mono library's load count (src/cinder-mono.c): SoundServiceFw came up and this boot is
        // healthy, so that load did not take the player down. Two uncleared counts put the library in
        // safe mode on the next boot.
        ::unlink("/data/cinder/mono_shim_boots");
        // The post-install cable pass ($CABLE_PASS in deploy/install_cinderhome.sh). The launcher
        // spends it on the boot after an install and honours it only if that delete worked, so one
        // still here means the delete failed and the cable escape was armed this boot anyway.
        // Removing it now stops a stale pass standing the escape down on some later boot.
        // The path MUST stay in step with $CABLE_PASS.
        if (::unlink("/data/cinder/cable_pass_once") == 0)
            clog_("healthy: removed a leftover post-install cable pass — the cable escape is armed");
    }
}

// The render thread calls mark_healthy_maybe() from its ~1/sec housekeeping block — but that block
// sits AFTER the `if (!g_deferred_done) { … deferred_up(); continue; }` gate, and deferred_up()
// BLOCKS that thread for as long as its guarded budgets allow (~69 s stable, ~173 s dev worst case).
// So the reset could not fire until feature init finished, which is the whole bug described above.
// This detached one-shot keeps ticking while the render thread is blocked, so "painted a frame and
// survived 8 s" clears the counter on time regardless of how slow the Sony services are.
void* healthy_timer(void*) {
    sleep(9);
    mark_healthy_maybe();
    return nullptr;
}

// DEV channel: an adb connection makes the gadget report CONFIGURED, which looks exactly like a PC
// data-host — so auto-MSC fires, hands /contents to the PC and UNMOUNTS it. That breaks adb-based
// development in a very confusing way: adb drops (the gadget re-enumerates), /contents reads come
// back empty, and files written there (logs, screenshots, the bad-boot counter) vanish mid-session.
// Observed 2026-07-26 while building the screenshot loop. On dev, auto-MSC is therefore OFF by
// default; create /contents/cinder_automsc_on to restore it. The Settings ▸ USB mode row still
// enters MSC manually on every channel, and stable is unchanged (auto-MSC is a real feature there).
bool dev_skip_auto_msc() {
#ifdef CINDER_DEV
    return !adv_on("automsc_on");
#else
    return false;
#endif
}
