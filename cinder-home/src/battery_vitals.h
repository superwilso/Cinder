// battery_vitals.h — battery detail and the rest of the device's vital signs.
//
// Moved out of main.cpp (2026-12-15); behaviour unchanged. Not self-contained: included once, inside main.cpp's anonymous namespace, at the point where this section used to sit, and relies on everything declared above it there.
#pragma once

// ── BATTERY DETAIL (Settings ▸ Battery) ───────────────────────────────────────────────────────
//
// Everything this device will actually say about its own cell. Cinder showed exactly one battery
// fact — the status-bar percentage — which is also the least trustworthy number available: it is a
// gauge estimate that moves in steps and says nothing about charging, voltage or heat.
//
// TWO SOURCES, kept apart on purpose.
//   * /sys/class/power_supply/battery/ — capacity, status, health, voltage_now. World-readable
//     (-r--r--r--), so uid 100 reads them directly with no helper. Four facts and no more: there is
//     NO fuel gauge on this platform, hence no current, no cycle count, no cell thermistor.
//   * /proc/regmon/bq24262/ — the charger IC, root-only, read through the setuid cinder-battery
//     helper. That is a fork, so it is only done while the screen showing it is actually open.
//
// The temperature is thermal_zone1 (`mtktspmic`), the PMIC's own sensor: BOARD, not battery. The UI
// labels it that way rather than passing it off as a cell temperature it cannot measure.
// Matches cinder.h's INT_MIN sentinel. Spelled out rather than via <climits> because this
// translation unit is also compiled by the off-device harness, which does not pull it in.
#define BATT_UNKNOWN (-2147483647 - 1)

// Read a small sysfs file, trimming trailing whitespace. On failure `out` is left EMPTY rather
// than filled with a placeholder: the UI prints these strings verbatim, so a failed read must not
// turn into a word the device never said.
static bool read_sysfs_text(const char* path, char* out, size_t n) {
    out[0] = '\0';
    FILE* f = std::fopen(path, "r");
    if (!f) return false;
    size_t got = std::fread(out, 1, n - 1, f);
    std::fclose(f);
    out[got] = '\0';
    while (got > 0 && (out[got - 1] == '\n' || out[got - 1] == '\r' ||
                       out[got - 1] == ' '  || out[got - 1] == '\t'))
        out[--got] = '\0';
    return got > 0;
}

static int read_sysfs_int(const char* path) {
    char buf[32];
    if (!read_sysfs_text(path, buf, sizeof buf)) return BATT_UNKNOWN;
    return (int)std::strtol(buf, nullptr, 10);
}

// Charger state, via the setuid helper. Fills `state`/`fault` from the bq24262 STATUS register and
// `raw` with every register as hex for the screen's footer.
//
// ONLY STATUS IS DECODED. STAT (bits 6:4) was checked against sysfs on device 2026-08-26 — it read
// 001 while `status` said Charging — and the fault field is 0 on a healthy charger. The other six
// registers are read and shown raw: this project has no bq24262 datasheet, and a plausible-looking
// bit split for the current limit or the regulation voltage would be a number the UI invented.
//
// Costs a fork, so the caller only asks while the Battery screen is open.
static void read_charger(int* state, int* fault, char* raw, size_t rawsz) {
    *state = -1; *fault = -1; raw[0] = '\0';
    FILE* p = ::popen("/system/vendor/cinder/bin/cinder-battery 2>/dev/null", "r");
    if (!p) return;
    char line[128];
    size_t used = 0;
    while (std::fgets(line, sizeof line, p)) {
        int idx = 0; unsigned v = 0;
        if (std::sscanf(line, "reg%d 0x%x", &idx, &v) != 2) continue;
        if (idx == 0) { *state = (int)((v >> 4) & 0x7); *fault = (int)(v & 0x7); }
        // Two hex digits per register, space separated — the whole map fits the footer line.
        int n = std::snprintf(raw + used, rawsz - used, used ? " %02X" : "%02X", v & 0xFF);
        if (n > 0 && (size_t)n < rawsz - used) used += (size_t)n;
    }
    ::pclose(p);
}

// Is anything feeding the cell? Defined further down, beside the battery guard that is its other
// caller; declared here because `push_battery_detail` needs it to tell "no input" from a fault.
static bool battery_charging();

// Gather and push the full readout. `with_charger` gates the fork; when false the charger fields
// are the helper's last reading ("unknown" before the first one, which the screen renders as a
// dash rather than as a wrong reading). Sending "unknown" on every sysfs-only push turned the
// open Device screen's CHARGER row into "Needs the battery helper" for two seconds after each
// battery tick, on a player that has the helper (seen 2026-10-24).
static void push_battery_detail(int pct, bool with_charger) {
    char status[32], health[32];
    read_sysfs_text("/sys/class/power_supply/battery/status", status, sizeof status);
    read_sysfs_text("/sys/class/power_supply/battery/health", health, sizeof health);
    int uv = read_sysfs_int("/sys/class/power_supply/battery/voltage_now");
    // voltage_now is in MICROvolts here (4091473 = 4.091 V). The UI wants millivolts.
    const int mv = (uv == BATT_UNKNOWN) ? BATT_UNKNOWN : uv / 1000;
    static int last_cstate = -1, last_cfault = -1;
    static char last_raw[64] = {0};
    if (with_charger) read_charger(&last_cstate, &last_cfault, last_raw, sizeof last_raw);
    int cstate = last_cstate, cfault = last_cfault;
    char raw[64];
    std::memcpy(raw, last_raw, sizeof raw);
    // NOTHING PLUGGED IN IS NOT A FAULT. With no VBUS the bq24262 puts a non-zero code in the
    // STATUS register's fault field, and the screen rendered it as `FAULT 2` on a healthy player
    // (reported 2026-09-18, with the cable out). The code is not decoded and will not be guessed
    // at — there is no datasheet for this part here — but the charger-detect nodes are unambiguous
    // and are the same ones battery_guard trusts to decide whether to switch the device off.
    //
    // Set here rather than in the UI because this is the only place that holds both readings, and
    // it applies even when the charger helper was not run: "on battery" is worth saying on its own.
    // The raw registers still go through untouched, so the code remains on the footer, and the
    // first time one appears it is logged — a fault field that changes on battery is worth having
    // in the log even though it is not worth a word on the screen.
    if (!battery_charging()) {
        static int logged_fault = -1;
        if (cfault > 0 && cfault != logged_fault) {
            logged_fault = cfault;
            char m[128];
            std::snprintf(m, sizeof m,
                          "battery: charger reports fault code %d with no input attached "
                          "(shown as ON BATTERY; raw %s)", cfault, raw[0] ? raw : "unread");
            clog_(m);
        }
        cstate = 4;   // cinder_ui::device::CHG_NO_INPUT
        cfault = 0;
    }
    cinder_set_battery_detail(pct, status, health, mv, cstate, cfault, raw);
}

// ── THE REST OF THE DEVICE'S VITAL SIGNS ──────────────────────────────────────────────────────
//
// Temperatures, clock, memory, storage, uptime. Every one of these is a world-readable file the
// app was already allowed to open — this is not new privilege, it is a screen for facts that were
// always in reach and never shown.
//
// The zone TYPE is matched rather than the index being trusted: a kernel that renumbered its
// thermal zones would otherwise silently report the CPU's temperature as the power IC's, and the
// three are several degrees apart, so the mistake would look like a plausible reading.
static void push_device_temps() {
    int cpu = BATT_UNKNOWN, pmic = BATT_UNKNOWN, abb = BATT_UNKNOWN;
    for (int z = 0; z < 8; z++) {
        char p[64], type[32];
        std::snprintf(p, sizeof p, "/sys/class/thermal/thermal_zone%d/type", z);
        if (!read_sysfs_text(p, type, sizeof type)) continue;
        std::snprintf(p, sizeof p, "/sys/class/thermal/thermal_zone%d/temp", z);
        if (std::strcmp(type, "mtktscpu") == 0)       cpu  = read_sysfs_int(p);
        else if (std::strcmp(type, "mtktspmic") == 0) pmic = read_sysfs_int(p);
        else if (std::strcmp(type, "mtktsabb") == 0)  abb  = read_sysfs_int(p);
    }
    cinder_set_device_temps(cpu, pmic, abb);
}

// CPU clock, governor, and how many cores are actually running.
//
// `cpu0` is the one that is always present, so it supplies the clock and the governor. The core
// count is walked rather than read from `/sys/devices/system/cpu/online`, whose format is a range
// list ("0-1", "0") that has to be parsed anyway — and which was observed disagreeing with
// `offline` a second later, because the `hotplug` governor parks the second core constantly.
// Counting `cpuN/online` directly gives a straight answer and cannot mis-parse.
static void push_device_cpu() {
    char gov[32];
    read_sysfs_text("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor", gov, sizeof gov);
    const int khz = read_sysfs_int("/sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq");
    const int max = read_sysfs_int("/sys/devices/system/cpu/cpu0/cpufreq/scaling_max_freq");
    int total = 0, online = 0;
    for (int c = 0; c < 8; c++) {
        char p[80];
        std::snprintf(p, sizeof p, "/sys/devices/system/cpu/cpu%d/cpufreq", c);
        struct stat st;
        // cpu0 has no `online` node on this kernel (it can never be taken down), so its presence
        // is inferred from having a cpufreq directory at all — which is also what makes it count
        // as online.
        std::snprintf(p, sizeof p, "/sys/devices/system/cpu/cpu%d", c);
        if (::stat(p, &st) != 0) continue;
        total++;
        std::snprintf(p, sizeof p, "/sys/devices/system/cpu/cpu%d/online", c);
        const int on = read_sysfs_int(p);
        if (on == BATT_UNKNOWN || on == 1) online++;   // no node = always on
    }
    cinder_set_device_cpu(khz, max, online, total, gov);
}

// Memory and the two volumes worth knowing about: the music partition (which is what fills up) and
// /data (which holds the art cache and the bad-boot state, and is small).
static void push_device_storage() {
    int mem_total = 0, mem_avail = 0;
    FILE* f = std::fopen("/proc/meminfo", "r");
    if (f) {
        char line[128];
        while (std::fgets(line, sizeof line, f)) {
            long v = 0;
            if (std::sscanf(line, "MemTotal: %ld kB", &v) == 1) mem_total = (int)v;
            else if (std::sscanf(line, "MemAvailable: %ld kB", &v) == 1) mem_avail = (int)v;
            // Older kernels (this one is 3.10) may not export MemAvailable. Free+cached is the
            // conventional stand-in and is closer to the truth than MemFree alone, which on a
            // device that caches album art reads alarmingly low for no reason.
            else if (!mem_avail && std::sscanf(line, "MemFree: %ld kB", &v) == 1) mem_avail = (int)v;
            else if (std::sscanf(line, "Cached: %ld kB", &v) == 1) mem_avail += (int)v;
        }
        std::fclose(f);
    }
    int music_total = 0, music_free = BATT_UNKNOWN, data_free = BATT_UNKNOWN;
    struct statvfs vfs;
    if (::statvfs("/contents", &vfs) == 0 && vfs.f_frsize) {
        // In MB, computed in 64-bit: a 55 GB volume in bytes overflows a 32-bit int long before
        // the division would bring it back into range.
        const unsigned long long unit = (unsigned long long)vfs.f_frsize;
        music_total = (int)((unsigned long long)vfs.f_blocks * unit / (1024ULL * 1024ULL));
        music_free  = (int)((unsigned long long)vfs.f_bavail * unit / (1024ULL * 1024ULL));
    }
    if (::statvfs("/data", &vfs) == 0 && vfs.f_frsize) {
        const unsigned long long unit = (unsigned long long)vfs.f_frsize;
        data_free = (int)((unsigned long long)vfs.f_bavail * unit / (1024ULL * 1024ULL));
    }
    cinder_set_device_storage(mem_total, mem_avail, music_total, music_free, data_free);
}

// Uptime and kernel release. Uptime comes from /proc/uptime rather than from our own start time —
// the launcher may have respawned us after a crash, and the question this row answers is how long
// the DEVICE has been up.
static void push_device_system() {
    char buf[64];
    int up = BATT_UNKNOWN;
    if (read_sysfs_text("/proc/uptime", buf, sizeof buf))
        up = (int)std::strtol(buf, nullptr, 10);
    // /proc/version is a whole sentence; the release is the third word.
    char kern[32] = {0};
    FILE* f = std::fopen("/proc/sys/kernel/osrelease", "r");
    if (f) {
        if (std::fgets(kern, sizeof kern, f)) {
            size_t n = std::strlen(kern);
            while (n > 0 && (kern[n - 1] == '\n' || kern[n - 1] == '\r')) kern[--n] = '\0';
        }
        std::fclose(f);
    }
    cinder_set_device_system(up, kern);
}

// Is external power attached? Read alongside the level, because every low-battery decision below
// is wrong on a charger: 3% and climbing is a device you just plugged in, not one about to die.
//
// THE CHARGER-DETECT NODES DECIDE IT, NOT THE BATTERY'S `status` STRING. This used to be
// `status != "Discharging"`, and this board's battery driver NEVER SAYS "Discharging". Measured on
// the reference device 2026-09-13, cable pulled and put back with a 2 s sysfs logger running:
//
//     status=Full         cap=100 usb=1 dc=0     (on the cable)
//     status=Not charging cap=94  usb=0 dc=0     (cable out — this is what "on battery" looks like)
//     status=Not charging cap=91  usb=1 dc=0     (cable back in, before charging resumes)
//     status=Charging     cap=99  usb=1 dc=0
//
// So on battery the old test read "charging", battery_guard returned on its first line for every
// discharge, and the player never warned and never powered off — it ran to the hardware cutoff with
// /contents mounted read-write. (Sony's own critical shutdown lives in the stock Qt app, which
// Cinder replaces, so nothing else was going to do it.) The same string also appears WITH the cable
// in, so no reading of it can separate the two states. `usb/online` and `dc/online` are the
// charger-detect result itself: both 0 on battery, one of them 1 on any cable or wall charger.
//
// The status string survives only as the fallback for a board with no online nodes, where
// "Discharging" and "Not charging" both mean nothing is feeding the cell. If nothing is readable at
// all, assume external power, i.e. never auto-shut-down: an unreadable device must not be switched
// off by a guess.
static bool battery_charging() {
    static const char* online[] = {
        "/sys/class/power_supply/usb/online",
        "/sys/class/power_supply/dc/online",    // this board's wall-charger supply (type Mains)
        "/sys/class/power_supply/ac/online",    // the same thing's name on other boards
    };
    bool any_node = false;
    for (const char* p : online) {
        FILE* f = std::fopen(p, "r");
        if (!f) continue;
        char buf[8] = {0};
        size_t got = std::fread(buf, 1, sizeof buf - 1, f);
        std::fclose(f);
        if (got == 0) continue;
        any_node = true;
        if (buf[0] == '1') return true;
    }
    if (any_node) return false;               // every supply that answered says it is offline

    static const char* status[] = {
        "/sys/class/power_supply/battery/status",
        "/sys/class/power_supply/Battery/status",
        "/sys/class/power_supply/bat/status",
    };
    for (const char* p : status) {
        FILE* f = std::fopen(p, "r");
        if (!f) continue;
        char buf[24] = {0};
        size_t got = std::fread(buf, 1, sizeof buf - 1, f);
        std::fclose(f);
        if (got == 0) continue;
        return std::strncmp(buf, "Discharging", 11) != 0 && std::strncmp(buf, "Not charging", 12) != 0;
    }
    return true;   // nothing readable at all: assume charging, i.e. never auto-shut-down
}

// Low battery: warn once, then shut down cleanly before the hardware browns out.
//
// This is not a power SAVING — it is protection. `/contents` is vfat with no journal, it holds the
// music library, the settings and the scrobbler log, and Cinder writes to it while playing. A flat
// battery mid-write is a corruption path on the exact partition whose corruption bricked this device
// on 2026-07-26. Sony has LowBatteryAlert and a critical shutdown; Cinder had neither.
//
// Called from the ~10 s battery gauge, so the level is already in hand.
static void battery_guard(int pct) {
    static bool warned = false;
    const bool charging = battery_charging();
    if (charging || pct > 10) {
        warned = false;              // re-arm, so the next discharge warns again
        return;
    }
    if (pct > 3) {
        if (!warned) {
            warned = true;
            char m[96];
            std::snprintf(m, sizeof m, "Battery %d%% — charge soon", pct);
            cinder_toast(m);
            clog_(m);
        }
        return;
    }
    // CRITICAL. Go down deliberately while there is still enough charge to finish the writes,
    // rather than being cut off mid-write. power_action already syncs before handing over.
    // Same self-guard as the idle auto-off: power_action returns only when the helper failed, and
    // a critical battery does not un-critical itself, so without the backoff this forks the helper
    // and repaints a toast on every battery poll until the cell is flat.
    static long long next_try_ms = 0;
    if (now_ms() < next_try_ms) return;
    next_try_ms = now_ms() + POWER_RETRY_MS;
    char m[128];
    std::snprintf(m, sizeof m, "power: battery %d%% and discharging — shutting down to protect /contents", pct);
    clog_(m);
    cinder_toast("Battery critical — shutting down");
    cinder_render_tick();            // let the toast reach the glass before the panel goes
    power_action(false);
}

// Real storage usage for the Settings ▸ Storage row, via statvfs (read-only — no Sony service).
// Formats "used / total GB" and pushes it. 64-bit math (f_blocks*frsize overflows 32-bit at this
// capacity). Tries the music mount first, then sensible fallbacks.
//
// AND THE CARD. The row used to report internal storage only, so a card that was in the slot but
// not mounted looked identical to a card that was fine — and "my SD music is missing" had no
// on-screen answer at all. Reported 2026-09-13 ("under storage it only shows the internal amount").
// A card in the slot now always says either its size or "SD not mounted". ASCII only: the row is
// drawn in the Mono face, and a glyph the bundled fonts lack costs the whole font fallback chain.
static bool storage_usage(const char* mount_point, double* used_gb, double* total_gb) {
    struct statvfs st;
    if (statvfs(mount_point, &st) != 0) return false;
    unsigned long frsize = st.f_frsize ? st.f_frsize : st.f_bsize;
    unsigned long long total = (unsigned long long)st.f_blocks * frsize;
    if (total == 0) return false;
    unsigned long long used = (unsigned long long)(st.f_blocks - st.f_bfree) * frsize;
    const double g = 1024.0 * 1024.0 * 1024.0;
    *used_gb = (double)used / g;
    *total_gb = (double)total / g;
    return true;
}

void report_storage() {
    static const char* mounts[] = { "/contents", "/mnt/media0", "/data", "/" };
    char buf[96] = {0};
    for (const char* m : mounts) {
        double used, total;
        if (!storage_usage(m, &used, &total)) continue;
        std::snprintf(buf, sizeof buf, "%.1f / %.0f GB", used, total);
        break;
    }
    if (sd_card_present()) {
        const size_t len = std::strlen(buf);
        const char* sep = len ? ", " : "";
        // As the card last answered; the push below asks it again, and sd_watch_tick reports a new
        // answer. Asked here, a card being scanned held the render thread past its watchdog (#83).
        int total = 0, free = 0;
        cinder_card_space(&total, &free);
        if (!sd_card_mounted())
            std::snprintf(buf + len, sizeof buf - len, "%sSD not mounted", sep);
        else if (total > 0)
            std::snprintf(buf + len, sizeof buf - len, "%sSD %.0f / %.0f GB", sep,
                          (total - free) / 1024.0, total / 1024.0);
        else
            std::snprintf(buf + len, sizeof buf - len, "%sSD", sep);
    }
    if (buf[0]) cinder_set_storage(buf);
    // The Storage screen's bars read the same volumes. Pushed only from the Device screen's
    // refresh before, so Storage opened first said "Not read yet" beside this row's 3.3 / 56 GB.
    push_device_storage();
}

// Watch the card's mount state from housekeeping: a stat and a read of /proc/mounts every 5 s, no
// Sony IPC.
//
// Two jobs. KEEP THE STORAGE ROW TRUE after boot: deferred_up reports storage once, a few seconds
// in, and Sony's storage service mounts a card only after checking its filesystem — for an exFAT
// card that check scales with the card, so on a big one the mount lands long after the report and
// the row would say "SD not mounted" for the whole boot. AND LEAVE EVIDENCE. "My SD music is
// missing" arrives as a comment on a forum, not a debugger session, and this log is the only
// witness: each change of state is one line, with the filesystem type, and a card that is in the
// slot but still unmounted a minute on says so once. Silent while a mass-storage session holds the
// card, because unmounted is then the correct state and the exit path reports on its own.
// Settings ▸ Playback ▸ Play DSD natively. Sony's A50 build converts every DSD file to PCM: its
// sound service fixes `builtin_dsd_process_mode` at 2 when it starts, because DmpFeature says this
// model has no native DSD. (A ZX300 starts with its stored setting instead: dsd_native.h.) The
// service's runtime setter takes the key without that check, and the single-ended jack also needs
// `se_hp_dsd_native_enabled` (analysis/RE_walkmanone_tunings.md section 10). Measured 2026-11-12 on
// a stock A55: with both at 1 a DSD64 file opens Sony's DSD output (`dsdenc`, DSD_U8) instead of
// S32_LE PCM on hw:0,4; with only the first it still
// converts (the second key reads back 0 either way, so its read-back proves nothing); back at 2
// and 0 it converts. Set once, it holds across track starts. Both go through the generic settings
// channel,
// SoundServiceSettings::SetParams("<key>=<value>") in libSoundServiceSettingsDmp.so, reached by
// dlopen so the Home app gains no DT_NEEDED. A member whose `this` is never read (r1 carries the
// string), so a dummy object stands in.
//
// OFF BY DEFAULT and silent while off: nothing is sent unless the switch has been on this boot.
// The setting lives in the service's memory only, so it is sent again when the switch flips and
// once at start.
static int sound_service_setting(const char* kv) {
    typedef int (*set_fn)(void* self, const std::string& kv);
    static set_fn f = nullptr;
    static bool tried = false;
    if (!tried) {
        tried = true;
        if (void* h = dlopen("libSoundServiceSettingsDmp.so", RTLD_NOW))
            f = (set_fn)dlsym(h, "_ZN3pst8services5sound20SoundServiceSettings9SetParamsERKNSt3__112basic_stringIcNS3_11char_traitsIcEENS3_9allocatorIcEEEE");
    }
    if (!f) return -1;
    alignas(8) unsigned char dummy[16] = {0};
    return f(dummy, std::string(kv));
}

// One of those settings read back as a number (GetParams, the same shape), or -1 where it cannot be.
static int sound_service_number(const char* key) {
    typedef int (*get_fn)(void* self, const std::string& key, std::string& out);
    static get_fn f = nullptr;
    static bool tried = false;
    if (!tried) {
        tried = true;
        if (void* h = dlopen("libSoundServiceSettingsDmp.so", RTLD_NOW))
            f = (get_fn)dlsym(h, "_ZN3pst8services5sound20SoundServiceSettings9GetParamsERKNSt3__112basic_stringIcNS3_11char_traitsIcEENS3_9allocatorIcEEEERS9_");
    }
    if (!f) return -1;
    alignas(8) unsigned char dummy[16] = {0};
    std::string v;
    if (f(dummy, std::string(key), v) != 0 || v.empty() || v[0] < '0' || v[0] > '9') return -1;
    return std::atoi(v.c_str());
}

// Does this player send DSD to the 3.5 mm jack as it is? Sony's own check, a static that reads
// `persist.sys.sony.icx.sehp.dsd` (analysis/RE_dmp_feature.md). 1, 0, or -1 where it cannot be asked.
static int se_jack_dsd_native() {
    typedef bool (*fn)();
    if (void* h = dlopen("libDmpFeature.so", RTLD_NOW))
        if (fn f = (fn)dlsym(h, "_ZN3pst10dmpfeature10DmpFeature23IsFeaturedSeHpDsdNativeEv")) return f() ? 1 : 0;
    return -1;
}
