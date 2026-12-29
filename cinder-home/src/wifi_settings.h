// wifi_settings.h — Settings > Wi-Fi: the setuid cinder-wifi helper, driven off the render thread.
//
// Moved out of main.cpp (2026-12-15); behaviour unchanged. Not self-contained: included once, inside main.cpp's anonymous namespace, at the point where this section used to sit, and relies on everything declared above it there.
#pragma once

#if defined(CINDER_DEV) && defined(CINDER_APP5)
#include "wifi_idle.h"
#endif

// ── Wi-Fi (Settings > Wi-Fi) ──────────────────────────────────────────────────────────────────────
// The radio, its driver and wpa_supplicant are the Wi-Fi install option's (wifi/ in the repo:
// modules built from Sony's own GPL kernel source). cinder-home runs as uid 100, so every step goes
// through the setuid cinder-wifi helper: fixed paths, one verb, the password on stdin.
//
// OFF THE RENDER THREAD. `on` loads four modules, powers the radio, joins and waits for DHCP — about
// ten seconds — and a scan waits four. One detached worker at a time runs the verb, then `status`,
// and leaves the text for wifi_tick() (render thread) to hand to the UI. A second request while one
// runs is dropped: the page shows WORKING… and its controls ignore taps until the answer lands.
static const char* const WIFI_HELPER = "/system/vendor/cinder/bin/cinder-wifi";
static pthread_mutex_t g_wifi_mu = PTHREAD_MUTEX_INITIALIZER;
static bool g_wifi_running = false;      // a worker is out
static bool g_wifi_ready = false;        // status (and maybe a scan) waiting for the render thread
static bool g_wifi_scan_ready = false;
static bool g_wifi_on = false;           // last status said the radio is on: poll it
static std::string g_wifi_status, g_wifi_note, g_wifi_scan;

// `awake`: a server is on (Share the drive, Play to this player, the phone remote, AirPlay), so
// the radio stays out of power save while connected; see `cinder-wifi awake`.
struct WifiJob { int act; std::string join; bool clock; bool lb; bool update; bool awake; };
static bool g_wifi_notes_ready = false, g_wifi_lb_set = false, g_wifi_up_set = false, g_wifi_newer = false;
static std::string g_wifi_lb_note, g_wifi_up_note;
// Install Cinder v…: the worker is downloading (no suspend, no auto power-off under it), and the
// release is staged, so the render thread restarts into Sony's updater (update_flash).
static volatile bool g_wifi_updating = false;
static bool g_wifi_flash = false;   // under g_wifi_mu
static bool g_wifi_connected = false;     // last status said connected (render thread only)
static long long g_wifi_last_update = -1; // monotonic ms of the last update check that ran
static int g_wifi_pending = 0;            // a user request that came while a worker was out
static std::string g_wifi_pending_join;   // (render thread only, as wifi_start's callers are)
static long long g_wifi_slept_at = 0;     // the idle sleep turned Wi-Fi off; 0 = the user's state

// Run the helper with `verb`; its stdout comes back in `out`. `in` (optional) is written to its
// stdin. Returns the exit code, -1 when it could not be run.
static int wifi_helper(const char* verb, const std::string* in, std::string* out) {
    char cmd[160];
    std::snprintf(cmd, sizeof cmd, "%s %s 2>&1", WIFI_HELPER, verb);
    FILE* p = ::popen(cmd, in ? "w" : "r");
    if (!p) return -1;
    if (in) {
        std::fwrite(in->data(), 1, in->size(), p);
    } else if (out) {
        char buf[512];
        size_t n;
        while ((n = std::fread(buf, 1, sizeof buf, p)) > 0) out->append(buf, n);
    }
    int rc = ::pclose(p);
    return rc == -1 ? -1 : ((rc >> 8) & 0xff);
}

static std::string last_line(const std::string& s) {
    size_t end = s.find_last_not_of("\n");
    if (end == std::string::npos) return "";
    size_t start = s.rfind('\n', end);
    return s.substr(start == std::string::npos ? 0 : start + 1, end - (start == std::string::npos ? 0 : start + 1) + 1);
}

static void* wifi_thread(void* arg) {
    WifiJob* job = static_cast<WifiJob*>(arg);
    std::string out, note, scan;
    int rc = 0;
    bool scanned = false;
    switch (job->act) {
        case CINDER_ACT_WIFI_ON: {
            rc = wifi_helper("on", nullptr, &out);
            size_t at = out.find("cinder_wifi.txt:");   // networks imported from the drive (#55)
            if (at != std::string::npos) clog_(("wifi: " + out.substr(at, out.find('\n', at) - at)).c_str());
            break;
        }
        case CINDER_ACT_WIFI_OFF: {
#if defined(CINDER_DEV) && defined(CINDER_APP5)
            // The jack log uses CLOCK_MONOTONIC since boot. Its copy in cinderhome.log
            // can arrive a second later. Time the actual helper, excluding the status poll.
            const long long begin = now_ms();
#endif
            rc = wifi_helper("off", nullptr, &out);
#if defined(CINDER_DEV) && defined(CINDER_APP5)
            char line[128];
            std::snprintf(line, sizeof line, "wifi: off helper mono_ms=%lld..%lld rc=%d",
                          begin, now_ms(), rc);
            clog_(line);
#endif
            break;
        }
        case CINDER_ACT_WIFI_SCAN: rc = wifi_helper("scan", nullptr, &scan); scanned = true; break;
        case CINDER_ACT_WIFI_JOIN:
            rc = wifi_helper("join", &job->join, nullptr);
            if (rc == 0) rc = wifi_helper("on", nullptr, &out);
            else out = rc == 2 ? "That password cannot be used" : "Could not save the network";
            break;
        case CINDER_ACT_WIFI_WPS:
            rc = wifi_helper("wps", nullptr, &out);
            if (rc == 0) rc = wifi_helper("on", nullptr, &out);
            break;
        case CINDER_ACT_WIFI_TIMESYNC: rc = wifi_helper("timesync", nullptr, &out); break;
        case CINDER_ACT_WIFI_LISTENBRAINZ:
        case CINDER_ACT_WIFI_UPDATE_CHECK:
        case CINDER_ACT_WIFI_UPDATE_INSTALL: break;   // after the status below: they need the link
        case CINDER_ACT_WIFI_FORGET:
            rc = wifi_helper("forget", nullptr, &out);
            wifi_helper("off", nullptr, nullptr);
            break;
        default: break;   // a status poll
    }
    // Settings > Wi-Fi > Set the clock: once connected, ask a time server. A failure here is only
    // logged; the link is up and the page should say so, not that the clock could not be set.
    bool connected = (job->act == CINDER_ACT_WIFI_ON || job->act == CINDER_ACT_WIFI_JOIN
                      || job->act == CINDER_ACT_WIFI_WPS) && rc == 0;
    if (connected && job->clock) {
        std::string ts;
        int trc = wifi_helper("timesync", nullptr, &ts);
        char tm[160];
        std::snprintf(tm, sizeof tm, "wifi: timesync -> rc=%d %s", trc, last_line(ts).c_str());
        clog_(tm);
    }
    // Overwrite the password copy before freeing it.
    std::fill(job->join.begin(), job->join.end(), '\0');
    if (rc != 0) note = last_line(scanned ? scan : out);
    if (scanned && rc != 0) scan.clear();
    std::string st;
    wifi_helper("status", nullptr, &st);
    // Over the link, as cinder-home itself (it is in the inet group): ListenBrainz and the update
    // check. Both only when the status says connected, and each only when its switch is on.
    bool online = st.find("state=connected") != std::string::npos;
    // Power save follows the servers. Applied on a change and after every (re)connect, since a new
    // association starts asleep. One worker runs at a time, so this needs no lock.
    static int ps_applied = -1;
    if (!online) {
        ps_applied = -1;
    } else if ((int)job->awake != ps_applied) {
        ps_applied = job->awake;
        int prc = wifi_helper(job->awake ? "awake" : "doze", nullptr, nullptr);
        char pm[96];
        std::snprintf(pm, sizeof pm, "wifi: power save %s -> rc=%d", job->awake ? "off (serving)" : "on", prc);
        clog_(pm);
    }
    bool do_lb = online && job->lb && (connected || job->act == CINDER_ACT_WIFI_LISTENBRAINZ);
    // Check now runs with no link too, as an install does: curl fails at once and the page says why.
    bool do_up = job->update && (online || job->act == CINDER_ACT_WIFI_UPDATE_CHECK);
    std::string lb_note, up_note;
    int up_rc = -2;
    if (do_lb) {
        long long off = 0;
        size_t at = st.find("utc_offset=");
        if (at != std::string::npos) off = std::atoll(st.c_str() + at + 11);
        char nb[96];
        int n = cinder_lb_submit("/contents/.scrobbler.log", off, nb, (int)sizeof nb);
        lb_note = nb;
        char lm[200];
        std::snprintf(lm, sizeof lm, "wifi: listenbrainz -> %d %s", n, nb);
        clog_(lm);
    }
    if (do_up) {
        char nb[96];
        up_rc = cinder_update_check(nb, (int)sizeof nb);
        up_note = nb;
        char lm[200];
        std::snprintf(lm, sizeof lm, "wifi: update check -> %d %s", up_rc, nb);
        clog_(lm);
    }
    // Minutes: the release is ~35 MB. Not gated on `online`: with no link curl fails at once and
    // the Wi-Fi page's strip says why.
    bool flash = false;
    if (job->act == CINDER_ACT_WIFI_UPDATE_INSTALL) {
        clog_("wifi: update install -> downloading");
        char nb[96];
        int src = cinder_update_stage(nb, (int)sizeof nb);
        char lm[200];
        std::snprintf(lm, sizeof lm, "wifi: update install -> %d %s", src, nb);
        clog_(lm);
        flash = src == 0;
        if (!flash) g_wifi_updating = false;
    }
    char m[200];
    std::snprintf(m, sizeof m, "wifi: act %d -> rc=%d%s%s", job->act, rc, note.empty() ? "" : " ", note.c_str());
    clog_(m);
    delete job;
    pthread_mutex_lock(&g_wifi_mu);
    g_wifi_status = st;
    g_wifi_note = note;
    if (scanned) { g_wifi_scan = scan; g_wifi_scan_ready = true; }
    // A send with nothing new keeps the last note ("Sent 3 songs") rather than blanking it.
    if (do_lb && !lb_note.empty()) { g_wifi_lb_note = lb_note; g_wifi_lb_set = true; g_wifi_notes_ready = true; }
    if (do_up) { g_wifi_up_note = up_note; g_wifi_up_set = true; g_wifi_newer = up_rc == 1; g_wifi_notes_ready = true; }
    if (flash) g_wifi_flash = true;
    g_wifi_ready = true;
    g_wifi_running = false;
    pthread_mutex_unlock(&g_wifi_mu);
    return nullptr;
}

// `act` will not run. A page that waits for its answer gets one: an empty scan, or an update that
// stopped. Without it, it would say "Looking for networks…" or "Checking…" and refuse every tap.
static void wifi_dropped(int act) {
    if (act == CINDER_ACT_WIFI_SCAN) cinder_set_wifi_scan("");
    if (act == CINDER_ACT_WIFI_UPDATE_CHECK || act == CINDER_ACT_WIFI_UPDATE_INSTALL) cinder_update_failed("");
}

// Start a worker for `act` (0 = just a status poll). `join`: the stdin bytes for a join.
static void wifi_start(int act, const std::string& join = std::string()) {
    pthread_mutex_lock(&g_wifi_mu);
    if (g_wifi_running) {
        pthread_mutex_unlock(&g_wifi_mu);
        // A poll can wait for the next one. Anything the user asked for runs when this worker is
        // done (wifi_tick): a dropped "off" left the radio up behind a switch that said off.
        if (act != 0 && act != CINDER_ACT_WIFI_LISTENBRAINZ) {
            // One waits, the newest.
            if (g_wifi_pending != act) wifi_dropped(g_wifi_pending);
            std::fill(g_wifi_pending_join.begin(), g_wifi_pending_join.end(), '\0');
            g_wifi_pending = act;
            g_wifi_pending_join = join;
            clog_("wifi: busy — request queued");
        }
        return;
    }
    g_wifi_running = true;
    pthread_mutex_unlock(&g_wifi_mu);
    pthread_attr_t at;
    pthread_attr_init(&at);
    pthread_attr_setdetachstate(&at, PTHREAD_CREATE_DETACHED);
    pthread_t th;
    // The update check: when the user taps Check now, else (with its switch on) once a day on a job
    // that may find the link up. Never beside an install, which fetches the release the user agreed to.
    // g_wifi_last_update moves only when a check actually ran (wifi_tick), so a poll before the
    // link is up does not use the day's check.
    bool due = g_wifi_last_update < 0 || now_ms() - g_wifi_last_update > 24LL * 3600 * 1000;
    const bool install = act == CINDER_ACT_WIFI_UPDATE_INSTALL;
    bool want_up = act == CINDER_ACT_WIFI_UPDATE_CHECK
                || (!install && due && cinder_wifi_updates() != 0
                    && (act == CINDER_ACT_WIFI_ON || act == CINDER_ACT_WIFI_JOIN || act == CINDER_ACT_WIFI_WPS
                        || g_wifi_connected));
    if (install) g_wifi_updating = true;   // from here, not from the download: USB must not take the drive
    WifiJob* job = new WifiJob{act, join, cinder_wifi_clock() != 0, cinder_wifi_lb() != 0, want_up,
                               cinder_wifi_serving() != 0 || cinder_wifi_airplay() != 0};
    if (pthread_create(&th, &at, wifi_thread, job) != 0) {
        delete job;
        pthread_mutex_lock(&g_wifi_mu);
        g_wifi_running = false;
        pthread_mutex_unlock(&g_wifi_mu);
        clog_("wifi: pthread_create FAILED");
        if (install) g_wifi_updating = false;
        wifi_dropped(act);
    }
    pthread_attr_destroy(&at);
}

static void radio_yield(const char* why);
static void airplay_yield();
static void wifi_act(int act) {
    g_wifi_slept_at = 0;   // the user's own choice from here on, not the idle sleep's
    if (act == CINDER_ACT_WIFI_OFF) {
        // End a stream before its network goes, rather than letting it starve (#59).
        radio_yield("Wi-Fi is off");
        airplay_yield();
    }
    if (act == CINDER_ACT_WIFI_JOIN) {
        unsigned char buf[128];
        int n = cinder_take_wifi_join(buf, (int)sizeof buf);
        if (n <= 0) {
            clog_(n == 0 ? "wifi: join with nothing to join" : "wifi: that network name cannot be joined");
            cinder_set_wifi_status("state=off\n", n == 0 ? "" : "That network name cannot be joined");
            return;
        }
        std::string join(reinterpret_cast<char*>(buf), (size_t)n);
        std::memset(buf, 0, sizeof buf);
        wifi_start(act, join);
        return;
    }
    wifi_start(act);
}

// Housekeeping, once a second on the render thread: say whether Wi-Fi is installed (once), hand
// finished results to the UI, and poll the status while the radio is on (15 s, 60 s screen off).
static void wifi_tick(long long now) {
    static int installed = -1;
    if (installed < 0) {
        installed = ::access(WIFI_HELPER, X_OK) == 0
                 && ::access("/system/vendor/cinder/wifi/wlan_mt.ko", R_OK) == 0;
        cinder_set_wifi_installed(installed);
        if (installed) {
            clog_("wifi: the Wi-Fi option is installed");
            // Settings > Wi-Fi > Turn on at start (off unless switched on).
            wifi_start(cinder_wifi_autostart() ? CINDER_ACT_WIFI_ON : 0);
        }
    }
    if (!installed) return;
    std::string st, note, scan;
    bool have = false, have_scan = false;
    pthread_mutex_lock(&g_wifi_mu);
    const bool free_now = !g_wifi_running;
    pthread_mutex_unlock(&g_wifi_mu);
    if (free_now && g_wifi_pending) {
        const int act = g_wifi_pending;
        std::string join;
        join.swap(g_wifi_pending_join);
        g_wifi_pending = 0;
        wifi_start(act, join);
        std::fill(join.begin(), join.end(), '\0');
    }
    pthread_mutex_lock(&g_wifi_mu);
    const bool flash = g_wifi_flash;
    g_wifi_flash = false;
    if (g_wifi_ready) { st = g_wifi_status; note = g_wifi_note; have = true; g_wifi_ready = false; }
    if (g_wifi_scan_ready) { scan = g_wifi_scan; have_scan = true; g_wifi_scan_ready = false; }
    pthread_mutex_unlock(&g_wifi_mu);
    if (have) {
        cinder_set_wifi_status(st.c_str(), note.c_str());
        g_wifi_on = st.find("state=off") == std::string::npos;
        g_wifi_connected = st.find("state=connected") != std::string::npos;
    }
    if (have_scan) cinder_set_wifi_scan(scan.c_str());
    if (flash) { update_flash(); g_wifi_updating = false; }   // returns only when it failed
    std::string lbn, upn;
    bool lb_set = false, up_set = false, newer = false;
    pthread_mutex_lock(&g_wifi_mu);
    if (g_wifi_notes_ready) {
        lbn = g_wifi_lb_note; upn = g_wifi_up_note; lb_set = g_wifi_lb_set; up_set = g_wifi_up_set;
        newer = g_wifi_newer;
        g_wifi_notes_ready = g_wifi_lb_set = g_wifi_up_set = g_wifi_newer = false;
    }
    pthread_mutex_unlock(&g_wifi_mu);
    if (up_set) g_wifi_last_update = now_ms();
    if (lb_set || up_set) cinder_set_wifi_notes(lb_set ? lbn.c_str() : nullptr, up_set ? upn.c_str() : nullptr);
    if (newer) cinder_toast(upn.c_str());
    // While on: the status every 15 s, and (only with its switch on) a ListenBrainz send every
    // 15 minutes, which is the same worker with the link already up.
    static long long last_poll = 0, last_lb = 0;
    // A server switched on or off: poll now, so power save follows at once rather than in 15 s.
    static int serving_was = -1;
    const int serving = cinder_wifi_serving() != 0 || cinder_wifi_airplay() != 0;
    const bool serving_moved = g_wifi_connected && serving != serving_was;
    if (serving_moved) serving_was = serving;
    // Screen off, every 60 s: each poll is three processes and a radio wake, and nobody is
    // looking. (Power save follows a server at once either way: serving_moved.)
    const long long poll_ms = g_screen_on ? 15000 : 60000;
    if (g_wifi_on && (now - last_poll >= poll_ms || serving_moved)) {
        last_poll = now;
        bool lb_due = cinder_wifi_lb() && now - last_lb >= 15LL * 60 * 1000;
        if (lb_due) last_lb = now;
        wifi_start(lb_due ? CINDER_ACT_WIFI_LISTENBRAINZ : 0);
    }
}

// For the LIVE theme toggle: match the backlight to the current theme.
void apply_backlight() { set_backlight(cinder_get_night()); }

// Power button = screen on/off. OFF writes backlight 0 (panel dark; the app keeps rendering so
// playback/Hold-state continue); ON restores the current theme's level. Pure sysfs write, no Sony
// service. Locking is independent (the Hold switch) — waking the screen never unlocks the touch.
// True while we are dropping the remainder of the contact that woke the panel. See the touch pump:
// waking must never also press whatever the finger landed on.
static bool g_touch_wake_swallow = false;
// The himax touch controller has a driver sysfs SLEEP switch — and something must write it, or
// the controller never scans and /dev/input/event1 stays silent forever (opens fine, EVIOCGABS
// answers, zero events — the exact 2026-07-02 symptom). The stock Qt app is what normally wakes
// it; with cinder-home as the Home app nothing did. Wampy has the same problem and the same fix
// (write "0" = awake, "1" = sleep): src/connector/hagoromo.cpp enableTouchscreen(). Paths are
// the A50-family node with the WM1Z variant as fallback (Wampy's pair, verbatim).
// Sony's touch-panel power switch, reached by dlopen so cinder-home gains no DT_NEEDED for it.
// Returns true if the service accepted the call; false means "not available, use the node path".
// The client is built once and kept — CreateInstance is a binder handshake, and this is called on
// every screen toggle.
// One DisplayServiceClient, shared by the touch-panel switch and the backlight. Built lazily and
// kept: CreateInstance is a binder handshake and both callers run on user gestures.
static void* display_client() {
    static void* cli = nullptr;
    static bool tried = false;
    if (tried) return cli;
    tried = true;
    void* h = dlopen("libDisplayService.so", RTLD_NOW);
    if (!h) { clog_("display: libDisplayService.so unavailable — sysfs node only"); return nullptr; }
    typedef void* (*mk)(void);
    mk f = (mk)dlsym(h, "_ZN3pst8services27DisplayServiceClientFactory14CreateInstanceEv");
    if (!f) { clog_("display: DisplayServiceClientFactory symbol missing"); return nullptr; }
    try { cli = f(); } catch (...) { cli = nullptr; }
    clog_(cli ? "display: DisplayServiceClient ready" : "display: DisplayServiceClientFactory returned null");
    return cli;
}

// THE BACKLIGHT SWITCH THAT ACTUALLY OWNS THE PANEL.
//
// `/sys/class/leds/lcd-backlight/brightness` is not it. Measured 2026-08-19: the node read 0 while
// the panel was still lit and DisplayService reported its own level of 2 — Sony's service holds the
// value and the LED node does not override it. So "brightness 0" dimmed nothing and the backlight
// kept drawing power, which is exactly what was reported.
//
// Slot 11 is `SetLCDBacklightBrightness(const uint32_t&)`. Used ONLY for the fully-off case and the
// restore from it: the service's scale is its own (it sat at 2, against the node's 0..255), so the
// day/night levels stay with the node rather than guessing a mapping. The level to come back to is
// whatever the service reported before we first touched it.
static bool display_backlight(unsigned level) {
    enum { VIDX_SetLCDBacklightBrightness = 11, VIDX_GetLCDBacklightBrightness = 12 };
    // Skip a write that changes nothing. Every theme toggle and brightness step calls through here
    // and this is a synchronous binder round trip on the render thread — the same thread a drag has
    // to keep up with. Observed sending the identical level five times in one session.
    static unsigned last = 0xFFFFFFFFu;
    if (level == last) return true;
    // AFTER A RECOVERY, NOT ONE MORE SONY CALL. This is a synchronous binder round trip on the
    // render thread with no guard around it, and the power key reaches it. Once run_guarded has
    // unwound a Sony call the IPC may be wedged, and this call then never returns: the recovery
    // banner is painted, the user presses power, and the UI is frozen for good. That is the
    // 2026-09-10 incident. The screen staying lit is recoverable; a frozen render thread is not.
    if (g_ipc_dead) return false;
    void* cli = display_client();
    if (!cli) return false;
    void** vt = *(void***)cli;
    try {
        typedef void (*fnwu)(void*, const unsigned*);
        ((fnwu)vt[VIDX_SetLCDBacklightBrightness])(cli, &level);
    } catch (...) { clog_("display: SetLCDBacklightBrightness threw"); return false; }
    last = level;
    char m[96];
    std::snprintf(m, sizeof m, "display: SetLCDBacklightBrightness(%u)", level);
    clog_(m);
    return true;
}

/// The service's own level before we ever wrote it — what a restore goes back to. 0 = not read yet.
unsigned g_disp_bl_saved = 0;

static void display_backlight_remember() {
    if (g_disp_bl_saved) return;
    if (g_ipc_dead) return;   // unguarded Sony IPC — see display_backlight
    void* cli = display_client();
    if (!cli) return;
    unsigned cur = 0;
    try {
        typedef void (*fnru)(void*, unsigned*);
        ((fnru)(*(void***)cli)[12])(cli, &cur);
    } catch (...) { return; }
    if (cur >= DISPLAY_BL_DAY) {   // below it is Cinder's own, left from the last run: Night or dark
        g_disp_bl_saved = cur;
        char m[72];
        std::snprintf(m, sizeof m, "display: remembered service backlight level %u", cur);
        clog_(m);
        return;
    }
    // SAY SO. A read that comes back 0 is why the day restore was silently skipped for a whole
    // session, and nothing in the log named it — the only clue was a `SetLCDBacklightBrightness(0)`
    // with no restore after it. Once per run: the client is either answering or it is not.
    static bool told = false;
    if (!told) {
        told = true;
        clog_("display: the service holds no day level — day restores use the default");
    }
}

// The lit panel's level: what the service held before Cinder, else its day level. Also sent on the way
// to stock: the service keeps its level over a restart, and a dark screen (0) or Night (1) left there
// by a crash showed Sony's app on a black panel (#83).
static void display_backlight_lit() {
    display_backlight_remember();
    display_backlight(g_disp_bl_saved ? g_disp_bl_saved : DISPLAY_BL_DAY);
}

static bool touch_panel_service(bool valid) {
    enum { VIDX_SetTouchPanelValidate = 13 };
    // Unguarded Sony IPC on the power-key path — see display_backlight. Returning false is not a
    // loss of function: the caller falls through to the sysfs sleep node, which needs no service.
    if (g_ipc_dead) return false;
    void* cli = display_client();
    if (!cli) return false;
    try {
        typedef int (*fnb)(void*, const bool*);
        void** vt = *(void***)cli;
        ((fnb)vt[VIDX_SetTouchPanelValidate])(cli, &valid);
    } catch (...) { clog_("touch: SetTouchPanelValidate threw"); return false; }
    char m[96];
    std::snprintf(m, sizeof m, "input: touch %s via DisplayService::SetTouchPanelValidate(%d)",
                  valid ? "WAKE" : "SLEEP", (int)valid);
    clog_(m);
    return true;
}

void touch_set_sleep(int slp) {
    static const char* paths[] = {
        "/sys/devices/platform/mt-i2c.1/i2c-1/1-0048/sleep",  // nw-a50/40/30/zx300
        "/sys/devices/platform/mt-i2c.1/i2c-1/1-0020/sleep",  // wm1z
    };
    auto write_node = [&](const char* p) -> bool {
        FILE* f = std::fopen(p, "w");
        if (!f) return false;
        std::fputc(slp ? '1' : '0', f); std::fputc('\n', f);
        std::fclose(f);
        char m[128];
        std::snprintf(m, sizeof m, "input: touch %s via %s", slp ? "SLEEP" : "WAKE", p);
        clog_(m);
        return true;
    };
    for (const char* p : paths)
        if (write_node(p)) return;
    // Wampy's two known paths aren't on this fw (observed 2026-07-02) — scan the i2c bus for any
    // device exposing a `sleep` attribute (on this platform only the touch controller has one).
    DIR* d = opendir("/sys/bus/i2c/devices");
    if (d) {
        struct dirent* de;
        bool hit = false;
        while ((de = readdir(d))) {
            if (de->d_name[0] == '.') continue;
            char p[160];
            std::snprintf(p, sizeof p, "/sys/bus/i2c/devices/%s/sleep", de->d_name);
            if (write_node(p)) hit = true;   // write every match (in practice: exactly one)
        }
        closedir(d);
        if (hit) return;
    }
    // No node on this unit — measured 2026-08-11, and the log line below has been printing on
    // every screen toggle since 2026-07-02, which means the touch controller has NEVER slept. It
    // is a capacitive panel scanning continuously with the screen off, so this was a real standby
    // cost hiding behind a "harmless" message.
    //
    // Sony does it through a service, not a node: DisplayService::SetTouchPanelValidate(bool),
    // vtable slot 13 (recovered from libDisplayService.so's .data.rel.ro relocations; see
    // cinder-probe --disp, which also proved the round trip reverses — GetTouchPanelValidate went
    // 1 → 0 → 1 across a --dispoff window on device).
    //
    // dlopen, NOT a link. A DT_NEEDED on the Home app for a path this thin is how you get a device
    // that boots to nothing (the libNfcService rule), and there is nothing to gain: if the handle
    // or the symbol is missing we simply fall through to the old no-op, exactly as today.
    //
    // Escape ladder: this only ever runs from screen_toggle() — the POWER-BUTTON blank — never
    // from the idle blank, which must keep touch alive to be woken by it. So the thing that
    // rescues a sleeping touch panel is a key event, which depends on strictly less than touch.
    // apply_touch_panel_valid(true) additionally runs on every wake and once at boot, so a stuck
    // "invalid" cannot outlive the next Power press or the next reboot.
    if (touch_panel_service(!slp)) return;
    if (!slp) clog_("input: touch WAKE — no touch sleep node found (harmless: the held evdev grab keeps events flowing; screen-off tap-drop is handled in input_pump)");
}

// The same from the render loop, which must not wait for it.
#include "latest_write.h"
static LatestWrite g_touch_sleep{touch_set_sleep};
