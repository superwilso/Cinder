// scenarios.cpp — boot the real main.cpp against fake services and assert on what it DID.
//
// Each scenario runs in its own process (main.cpp is full of one-shot static state — g_deferred_done,
// g_render_ready, the pump thread — so a second boot in the same process would not be a boot). The
// runner script invokes this binary once per scenario name; `all` is only for eyeballing.
//
// What these test that nothing else can: the app's BEHAVIOUR OVER TIME. Every Bluetooth defect this
// project has shipped was a sequencing or a pacing defect — a bring-up step that ran before the
// service existed and was never retried, a poll that never backed off, a switch that believed its
// own state instead of the radio's. A pure-function test cannot see any of that; a 60-second boot
// trace shows all of it.
#include "harness.h"
#ifdef CINDER_HARNESS_REAL_FFI
#include "cinder.h"   // the real UI's own answers, for the real-* scenarios
#endif
#include "../src/zappin_policy.h"

#include <cstdio>
#include <cstring>
#include <cstdlib>
#include <string>
#include <time.h>
#include <spawn.h>
#include <sys/wait.h>
extern char** environ;

static int g_fails = 0;
static bool g_skipped = false;
static const char* g_scenario = "?";

static void check(bool ok, const char* what) {
    std::printf("  %s %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok) g_fails++;
}

static void check_eq(long long got, long long want, const char* what) {
    bool ok = got == want;
    std::printf("  %s %s (got %lld, want %lld)\n", ok ? "ok  " : "FAIL", what, got, want);
    if (!ok) g_fails++;
}

static void check_range(long long got, long long lo, long long hi, const char* what) {
    bool ok = got >= lo && got <= hi;
    std::printf("  %s %s (got %lld, want %lld..%lld)\n", ok ? "ok  " : "FAIL", what, got, lo, hi);
    if (!ok) g_fails++;
}

// A device that is working: the renderer presents frames, the library DB opens, the audio pump
// starts. Scenarios override individual pieces to describe the failure they are about.
// The two states of the library volume, as /proc/mounts shows them. Only the " /contents " line
// is load-bearing (contents_mounted greps for exactly that), but the rest is kept so the fake reads
// like the real file rather than like a fixture.
static const char* kMountsWithContents =
    "rootfs / rootfs rw 0 0\n"
    "/emmc@usrdata /data ext4 rw,nodev,noexec,noatime 0 0\n"
    "/emmc@contents /contents vfat rw,noexec,noatime,fmask=0000,dmask=0000 0 0\n";
static const char* kMountsNoContents =
    "rootfs / rootfs rw 0 0\n"
    "/emmc@usrdata /data ext4 rw,nodev,noexec,noatime 0 0\n";

static void healthy_device(void) {
    // A fake /tmp, so the app's marker files (the once-per-boot restart mark) stay in this
    // scenario's tree: a write is only redirected when its directory exists there.
    cinder_harness_fs_write("/tmp/.harness", "");
    cinder_harness_script("cinder_frames_presented", 1);
    cinder_harness_script("cinder_render_init", 0);
    cinder_harness_script("cinder_db_open", 0);
    cinder_harness_script("cinder_audio_init", 0);

    // …and hardware for it to read. Without these the app runs against a device with no battery, no
    // charger state and no headphone jack, which is a fine default and a useless fixture: every
    // rule that matters here is an EDGE on one of these files.
    cinder_harness_fs_write("/sys/class/power_supply/battery/capacity", "74\n");
    cinder_harness_fs_write("/sys/class/power_supply/battery/status", "Discharging\n");
    cinder_harness_fs_write("/sys/class/power_supply/usb/online", "0\n");
    cinder_harness_fs_write("/sys/class/power_supply/usb/present", "0\n");
    // The other charger-detect nodes, faked so a scenario never reads the build machine's: `dc` is
    // this board's wall-charger supply (type Mains), `ac` the name other boards use for it.
    cinder_harness_fs_write("/sys/class/power_supply/dc/online", "0\n");
    cinder_harness_fs_write("/sys/class/power_supply/ac/online", "0\n");
    cinder_harness_fs_write("/sys/class/android_usb/android0/state", "DISCONNECTED\n");
    cinder_harness_fs_write("/sys/class/switch/cxd3778gf_h2w/state", "1\n");   // headphones in
    cinder_harness_fs_mkdir("/data/cinder");   // so the bad-boot counter can be cleared
    cinder_harness_fs_mkdir("/contents");
    // The launcher's log target has to EXIST: entering USB-MSC moves the app's fds off /contents
    // and puts them back on the way out, and with no file to go back to they land on /dev/null and
    // everything after the session is invisible.
    cinder_harness_fs_write("/contents/cinderhome.log", "");
    // AND A MOUNT TABLE. /contents being mounted is a fact the app reads from /proc/mounts, and
    // with no fake for it the app read the BUILD MACHINE's — where /contents has never been
    // mounted, so every scenario silently ran against a device whose library volume was missing.
    // Nothing noticed until something was taught to care (usb-msc reclaim). The MSC helper is what
    // moves this line, so the fake `system()` moves it too; see harness.cpp.
    cinder_harness_fs_write("/proc/mounts", kMountsWithContents);
}

// ── the app reaches the end of the easel lifecycle and brings itself up ──────────────────────
// These exercise the real main.cpp receiver path through an opt-in fake BtPlayerService. The fake
// returns its own fixed codec value; these scenarios test capability-call sequencing, not a phone's
// negotiated codec or the UI's displayed codec.
static void s_rx_offers_codecs_before_wait_and_reoffers_after_idle(void) {
    healthy_device();
    cinder_harness_bt_set_radio(1);
    cinder_harness_rx_service_enable(1);
    cinder_harness_rx_wait_status(1); // keep idle so the five-second receiver self-heal is exercised
    cinder_harness_state_set("rx_on", 0);
    cinder_harness_state_set_at(18000, "rx_on", 1);
    cinder_harness_set_budget_ms(28000);
    cinder_harness_run();

    check(cinder_harness_count("rx:SetAAC") >= 2, "AAC capability offered on entry and idle self-heal");
    check(cinder_harness_count("rx:SetLDAC") >= 2, "LDAC capability offered on entry and idle self-heal");
    check(cinder_harness_count("rx:RequestStartConnectWait") >= 2,
          "idle self-heal reopens receiver connect-wait");
    check_eq(cinder_harness_arg("rx:SetAAC", 0), 1, "AAC is enabled for reception");
    check_eq(cinder_harness_arg("rx:SetLDAC", 0), 1, "LDAC is enabled for reception");
    check(cinder_harness_before("rx:SetAAC", "rx:RequestStartConnectWait") == 1,
          "AAC capability is set before opening the receiver wait");
    check(cinder_harness_before("rx:SetLDAC", "rx:RequestStartConnectWait") == 1,
          "LDAC capability is set before opening the receiver wait");
    check(cinder_harness_last_before("rx:SetAAC", "rx:RequestStartConnectWait") == 1,
          "AAC is offered again before the self-heal wait reopens");
    check(cinder_harness_last_before("rx:SetLDAC", "rx:RequestStartConnectWait") == 1,
          "LDAC is offered again before the self-heal wait reopens");
}

static void s_rx_setter_failure_does_not_skip_wait(void) {
    healthy_device();
    cinder_harness_bt_set_radio(1);
    cinder_harness_rx_service_enable(1);
    cinder_harness_rx_setter_results(0, 0);
    cinder_harness_state_set("rx_on", 0);
    cinder_harness_state_set_at(18000, "rx_on", 1);
    cinder_harness_set_budget_ms(24000);
    cinder_harness_run();

    check_eq(cinder_harness_arg("rx:SetAAC:result", 0), 0, "fake AAC setter rejects the offer");
    check_eq(cinder_harness_arg("rx:SetLDAC:result", 0), 0, "fake LDAC setter rejects the offer");
    check(cinder_harness_count("rx:RequestStartConnectWait") >= 1,
          "receiver wait still opens after both setters reject");
    check(cinder_harness_before("rx:SetLDAC", "rx:RequestStartConnectWait") == 1,
          "the existing connection sequence follows the independent setter attempts");
}

static void s_rx_reentry_reoffers_codecs(void) {
    healthy_device();
    cinder_harness_bt_set_radio(1);
    cinder_harness_rx_service_enable(1);
    cinder_harness_state_set("rx_on", 0);
    cinder_harness_state_set_at(18000, "rx_on", 1);
    cinder_harness_state_set_at(26000, "rx_on", 0);
    cinder_harness_state_set_at(30000, "rx_on", 1);
    cinder_harness_set_budget_ms(36000);
    cinder_harness_run();

    check_eq(cinder_harness_count_between("rx:SetAAC", 18000, 26000), 1,
             "AAC is offered once on initial entry");
    check_eq(cinder_harness_count_between("rx:SetLDAC", 18000, 26000), 1,
             "LDAC is offered once on initial entry");
    check_eq(cinder_harness_count_between("rx:RequestStartConnectWait", 18000, 26000), 1,
             "connect-wait opens once on initial entry");
    check_eq(cinder_harness_count_between("rx:SetAAC", 26000, 30000), 0,
             "AAC is not reconfigured while receiver mode is off");
    check_eq(cinder_harness_count_between("rx:SetLDAC", 26000, 30000), 0,
             "LDAC is not reconfigured while receiver mode is off");
    check_eq(cinder_harness_count_between("rx:RequestStartConnectWait", 26000, 30000), 0,
             "connect-wait stays closed while receiver mode is off");
    check_eq(cinder_harness_count_between("rx:SetAAC", 30000, 36000), 1,
             "AAC is configured exactly once on re-entry");
    check_eq(cinder_harness_count_between("rx:SetLDAC", 30000, 36000), 1,
             "LDAC is configured exactly once on re-entry");
    check_eq(cinder_harness_count_between("rx:RequestStartConnectWait", 30000, 36000), 1,
             "receiver wait opens exactly once on re-entry");
    check(cinder_harness_last_before("rx:SetAAC", "rx:RequestStartConnectWait") == 1,
          "AAC reconfiguration precedes the re-entry wait");
    check(cinder_harness_last_before("rx:SetLDAC", "rx:RequestStartConnectWait") == 1,
          "LDAC reconfiguration precedes the re-entry wait");
}

static void s_rx_missing_service_degrades(void) {
    healthy_device();
    cinder_harness_bt_set_radio(1);
    cinder_harness_state_set("rx_on", 0);
    cinder_harness_state_set_at(18000, "rx_on", 1);
    cinder_harness_set_budget_ms(24000);
    cinder_harness_run();

    check(cinder_harness_count("dlopen:libBtPlayerService.so") >= 1,
          "receiver service is loaded lazily when the mode is entered");
    check_eq(cinder_harness_count("rx:SetAAC"), 0, "no AAC virtual call when the optional service is absent");
    check_eq(cinder_harness_count("rx:SetLDAC"), 0, "no LDAC virtual call when the optional service is absent");
    check_eq(cinder_harness_count("cinder_render_init"), 1, "missing receiver service does not stop Home");
}

static void s_rx_ldac_fault_keeps_ipc_kill_switch(void) {
    healthy_device();
    cinder_harness_bt_set_radio(1);
    cinder_harness_rx_service_enable(1);
    cinder_harness_rx_fault_ldac(1);
    cinder_harness_state_set("rx_on", 0);
    cinder_harness_state_set_at(18000, "rx_on", 1);
    cinder_harness_set_budget_ms(24000);
    cinder_harness_run();

    check_eq(cinder_harness_count("rx:SetAAC"), 1, "AAC call completed before the faulting LDAC call");
    check_eq(cinder_harness_count("rx:SetLDAC"), 1, "LDAC fake raised SIGSEGV inside its guard");
    check_eq(cinder_harness_count("rx:RequestStartConnectWait"), 0,
             "the shared IPC kill switch suppresses wait after a guarded fault");
    // Up to Cinder's own restart: a real one ends the process there, the fake one returns.
    const long long restart = cinder_harness_first_ms("ipc:restart");
    check(restart > 18000, "Cinder restarts itself after the fault");
    check_eq(cinder_harness_count_between("cinder_set_ipc_dead", 0, restart), 1,
             "the guarded fault reports Sony IPC as dead to the UI");
    check_eq(cinder_harness_arg("cinder_set_ipc_dead", 0), 1,
             "the reported Sony IPC kill switch is set, not cleared");
    check_eq(cinder_harness_count("cinder_render_init"), 1,
             "a recovered receiver IPC fault leaves Home running");
}

static void s_rx_codec_policy(int pref, int expect_aac, int expect_ldac) {
    healthy_device();
    cinder_harness_bt_set_radio(1);
    cinder_harness_rx_service_enable(1);
    cinder_harness_state_set("rx_on", 0);
    cinder_harness_state_set("rx_codec_pref", pref);
    cinder_harness_state_set_at(18000, "rx_on", 1);
    cinder_harness_set_budget_ms(24000);
    cinder_harness_run();

    check_eq(cinder_harness_count_between("rx:SetAAC", 18000, 24000), 1,
             "the selected AAC capability is applied once on entry");
    check_eq(cinder_harness_count_between("rx:SetLDAC", 18000, 24000), 1,
             "the selected LDAC capability is applied once on entry");
    check_eq(cinder_harness_arg("rx:SetAAC", 0), expect_aac,
             "main.cpp passes the selected AAC capability to the real service call");
    check_eq(cinder_harness_arg("rx:SetLDAC", 0), expect_ldac,
             "main.cpp passes the selected LDAC capability to the real service call");
    check(cinder_harness_before("rx:SetAAC", "rx:RequestStartConnectWait") == 1,
          "AAC policy is applied before negotiation begins");
    check(cinder_harness_before("rx:SetLDAC", "rx:RequestStartConnectWait") == 1,
          "LDAC policy is applied before negotiation begins");
}

static void s_rx_pref_ldac_only(void) { s_rx_codec_policy(1, 0, 1); }
static void s_rx_pref_aac_only(void)  { s_rx_codec_policy(2, 1, 0); }
static void s_rx_pref_sbc_only(void)  { s_rx_codec_policy(3, 0, 0); }

static void s_rx_active_preference_reconnects_once(void) {
    healthy_device();
    cinder_harness_bt_set_radio(1);
    cinder_harness_rx_service_enable(1);
    cinder_harness_input_enable();
    cinder_harness_state_set("rx_on", 0);
    cinder_harness_state_set("rx_codec_pref", 0);
    cinder_harness_state_set_at(18000, "rx_on", 1);
    // Mimic the navigator changing its independent preference before it hands the action to C++.
    cinder_harness_state_set_at(22000, "rx_codec_pref", 1);
    cinder_harness_script("cinder_tap", 58 /* CINDER_ACT_RX_CODEC_CHANGED */);
    cinder_harness_tap_at(22000, 360, 396); // LDAC preference chip
    cinder_harness_set_budget_ms(26000);
    cinder_harness_run();

    check_eq(cinder_harness_count_between("rx:RequestStopConnectWait", 22000, 26000), 1,
             "one changed preference stops the old connect-wait once");
    check_eq(cinder_harness_count_between("rx:RequestDisconnection", 22000, 26000), 1,
             "one changed preference disconnects the old sink once");
    check_eq(cinder_harness_count_between("rx:SetAAC", 22000, 26000), 1,
             "the new AAC capability is set once");
    check_eq(cinder_harness_count_between("rx:SetLDAC", 22000, 26000), 1,
             "the new LDAC capability is set once");
    check_eq(cinder_harness_count_between("rx:RequestStartConnectWait", 22000, 26000), 1,
             "the new preference starts exactly one negotiation");
    check_eq(cinder_harness_arg("rx:SetAAC", 1), 0, "LDAC preference disables AAC offering");
    check_eq(cinder_harness_arg("rx:SetLDAC", 1), 1, "LDAC preference retains LDAC offering");
    check(cinder_harness_last_before("rx:RequestStopConnectWait", "rx:SetAAC") == 1,
          "connect-wait stops before new capabilities are applied");
    check(cinder_harness_last_before("rx:RequestDisconnection", "rx:SetAAC") == 1,
          "the old sink disconnects before new capabilities are applied");
    check(cinder_harness_last_before("rx:SetLDAC", "rx:RequestStartConnectWait") == 1,
          "the new capabilities are applied before negotiation resumes");
}

static void s_rx_inactive_preference_preserves_local_playback(void) {
    healthy_device();
    cinder_harness_bt_set_radio(1);
    cinder_harness_rx_service_enable(1);
    cinder_harness_input_enable();
    cinder_harness_state_set("rx_on", 0);
    cinder_harness_script("cinder_tap", 58 /* CINDER_ACT_RX_CODEC_CHANGED */);
    cinder_harness_tap_at(20000, 360, 396);
    cinder_harness_set_budget_ms(24000);
    cinder_harness_run();

    check_eq(cinder_harness_count("dlopen:libBtPlayerService.so"), 0,
             "saving an inactive receiver preference does not open Sony's receiver service");
    check_eq(cinder_harness_count("rx:SetAAC"), 0, "no receiver setter while the mode is off");
    check_eq(cinder_harness_count("rx:SetLDAC"), 0, "no receiver setter while the mode is off");
    check_eq(cinder_harness_count("rx:RequestStartConnectWait"), 0,
             "no receiver connect-wait while the mode is off");
    check_eq(cinder_harness_count("rx:RequestDisconnection"), 0,
             "no receiver disconnect while the mode is off");
    check_eq(cinder_harness_count("cinder_zappin_abandon"), 0,
             "a saved preference does not abandon local Zappin state");
}


static void s_boot(void) {
    healthy_device();
    cinder_harness_bt_add_paired("WH-1000XM4", 0x91);
    cinder_harness_set_budget_ms(20000);
    cinder_harness_run();

    check(cinder_harness_count("easel:OnForeground") == 1, "reached Foreground");
    check(cinder_harness_count("cinder_render_init") == 1, "renderer brought up once");
    check(cinder_harness_count("cinder_db_open") == 1, "library DB opened once (no retry storm)");
    check(cinder_harness_count("cinder_audio_pump_start") == 1, "framework event pump started");
    check(cinder_harness_before("cinder_audio_pump_start", "cinder_audio_init") == 1,
          "event pump starts BEFORE the PlayerService connect");
    check(cinder_harness_count("easel:StopBootAnimation") >= 1, "boot animation killed");
    // Nothing reads it: the codec goes to the radio itself (apply_bt_codec).
    check_eq(cinder_harness_count("fopen:/contents/cinder_bt.conf"), 0, "cinder_bt.conf is left alone");

    // PR #3: both of these used to happen only when the user opened the Bluetooth screen, so a
    // headphone that was already paired was invisible until then and the notification listener —
    // which is what makes a connection event arrive at all — was never registered at boot.
    check(cinder_harness_count("BtCommon::GetPairedDeviceInfo") >= 1,
          "paired-device list read during boot");
    check(cinder_harness_count("BtCommon::AddListener") >= 1,
          "BtCommon notification listener registered during boot");
}

// ── a real player's map (tools/map_player.sh): boot on what that player's kernel really reports ──
// Opt-in: CINDER_HARNESS_MAP=/path/to/map. Without it the scenario passes as a skip, so CI and a
// plain run.sh are unchanged. The map is COPIED into this run's tree — never written — and wins
// over healthy_device()'s invented values wherever it has a file. What it reports matters as much
// as what it checks: every /sys and /proc path the app opened that the map does not have is a path
// this player does not have either (the map reads every path the source names), i.e. a feature
// probing hardware that is not there, or a path that is simply wrong.
static void print_absent(const char* name, int count, void* ctx) {
    const char* p = std::strchr(name, ':') + 1;
    if (std::strncmp(p, "/sys/", 5) && std::strncmp(p, "/proc/", 6)) return;
    std::printf("         absent on this player: %s (%d open%s)\n", p, count, count == 1 ? "" : "s");
    ++*static_cast<int*>(ctx);
}

// healthy_device(), then the map over it. Without a map: false and a skip line — unless the
// scenario can do without one (`optional`), and then it runs on healthy_device()'s invented values.
// That is what CI gets: no map exists there (a map is a person's library and settings).
static bool seed_from_map(bool optional = false) {
    const char* map = std::getenv("CINDER_HARNESS_MAP");
    if (!map || !*map) {
        if (optional) {
            std::printf("  (no CINDER_HARNESS_MAP: an invented device, no library)\n");
            healthy_device();
            return true;
        }
        std::printf("  skip (set CINDER_HARNESS_MAP to a tools/map_player.sh directory)\n");
        g_skipped = true;
        return false;
    }
    healthy_device();
    // The tree's root, from where one probe file lands.
    cinder_harness_fs_write("/.map_root", "");
    char root[1024];
    if (!cinder_harness_fs_resolve("/.map_root", "r", root, (int)sizeof root)) {
        check(false, "found the harness's filesystem tree");
        return false;
    }
    root[std::strlen(root) - std::strlen("/.map_root")] = 0;
    // posix_spawn, not system(): the harness's own system() records the command and runs nothing.
    const std::string from = std::string(map) + "/fs/.", to = std::string(root) + "/";
    char* argv[] = {(char*)"cp", (char*)"-a", (char*)from.c_str(), (char*)to.c_str(), nullptr};
    pid_t pid = 0;
    int st = -1;
    if (posix_spawnp(&pid, "cp", nullptr, nullptr, argv, environ) == 0) waitpid(pid, &st, 0);
    check(st == 0, "the map copied into this run's tree");
    // The cover cache makes its own directory, which the tree only redirects for opens.
    setenv("CINDER_ART_CACHE", (to + "data/cinder/artcache").c_str(), 1);
    return st == 0;
}

static void s_real_player(void) {
    // With the real UI linked this boot is worth running even without a map: the shell and the UI
    // starting together is the point. With the stubs it is s_boot again, so it needs the map.
#ifdef CINDER_HARNESS_REAL_FFI
    if (!seed_from_map(true)) return;
#else
    if (!seed_from_map()) return;
#endif
    cinder_harness_set_budget_ms(20000);
    cinder_harness_run();

    check(cinder_harness_count("easel:OnForeground") == 1, "reached Foreground on the real values");
#ifdef CINDER_HARNESS_REAL_FFI
    // The real renderer: count what it presented, not calls to a stub that is not linked.
    check(cinder_frames_presented() > 100, "the real UI presented frames");
#else
    check(cinder_harness_count("cinder_render_tick") > 100, "painting frames");
#endif
    char bc[8] = {0};
    cinder_harness_fs_read("/data/cinder/bootcount", bc, (int)sizeof bc - 1);
    check(bc[0] == '0', "the boot was marked healthy (bootcount 0)");
    const char* map = std::getenv("CINDER_HARNESS_MAP");
    if (!map || !*map) return;   // "not on this player" means nothing without a player's map
    int absent = 0;
    cinder_harness_each_name("fopen(absent):", print_absent, &absent);
    cinder_harness_each_name("open(absent):", print_absent, &absent);
    std::printf("  info %d /sys or /proc path(s) the app opened are not on this player\n", absent);
}

// ── the first ▶ after a boot plays what was saved, across the shell and the real UI ───────────
// The 2026-11-01 fault: g_playing started true, so the first press of ▶ on a boot that restored a
// queue went out as a Pause and only the second one played. Here the real UI restores the map's
// queue (resume.conf, queue.conf) and the real shell carries the press out, so the whole path —
// the tap, the UI's pending play, the shell's queue hand-off — is the one the player runs.
// The map was taken over adb, on the cable: as it stands the shell sees a computer and goes to USB
// storage, which is right, and takes the screen. The real-* scenarios start off the cable.
static void off_cable(void) {
    cinder_harness_fs_write("/sys/class/power_supply/usb/online", "0\n");
    cinder_harness_fs_write("/sys/class/power_supply/usb/present", "0\n");
    cinder_harness_fs_write("/sys/class/android_usb/android0/state", "DISCONNECTED\n");
}

static void plug_into_pc_at(long long ms) {
    cinder_harness_fs_write_at(ms, "/sys/class/power_supply/usb/online", "1\n");
    cinder_harness_fs_write_at(ms, "/sys/class/power_supply/usb/present", "1\n");
    cinder_harness_fs_write_at(ms, "/sys/class/android_usb/android0/state", "CONFIGURED\n");
}

// These are about the shell and the real UI together; with the recording stubs there is no UI to
// flip a theme or pick a row, so they skip.
static bool real_ui_only(void) {
#ifdef CINDER_HARNESS_REAL_FFI
    return true;
#else
    std::printf("  skip (needs the real UI: CINDER_HARNESS_REAL_FFI=1)\n");
    g_skipped = true;
    return false;
#endif
}

// Settings lines added after whatever the settings file already says: the loader reads top to
// bottom, so a later line wins over the map's.
static void settings_append(const char* lines) {
    static char buf[1 << 16];
    const char* path = "/contents/cinder_settings.conf";
    int n = cinder_harness_fs_read(path, buf, (int)sizeof buf - 1);
    std::string s(buf, n > 0 ? (size_t)n : 0);
    if (!s.empty() && s.back() != '\n') s += '\n';
    cinder_harness_fs_write(path, (s + lines).c_str());
}

// Start these taps on Now Playing even with a pre-v0.5 map. Only the disposable copy
// gets the default Big layout and toolbar. The first start has its own scenario.
static bool playback_fixture(const char* options = "") {
    if (!real_ui_only() || !seed_from_map()) return false;
    off_cable();
    settings_append("home_screen=now_playing\nnight=0\nnight_sched=0\nscreen_off=30\n");
#ifdef CINDER_APP5
    cinder_harness_fs_write("/contents/cinder_v5.conf",
        (std::string("v5_intro=1\nv5_size=big\n") + options).c_str());
#else
    (void)options;
    settings_append("onboarding=1\nbig_view=1\nbig_bar=0\nbig_icons=0\nstyle=cinder\n");
#endif
    cinder_harness_input_enable();
    return true;
}

static void tap_play_at(long long ms) {
#ifdef CINDER_APP5
    cinder_harness_tap_at(ms, 240, 668);   // Cinder, Big, whole cover
#else
    cinder_harness_tap_at(ms, 240, 692);
#endif
}

static void check_restored_queue(bool skipped_first = false) {
    const int count = cinder_harness_audio_queue_count();
    const int start = cinder_harness_audio_queue_start();
    std::printf("         queue handed over: %d tracks from index %d\n", count, start);
    check(count > 0, "the queue is the restored one, not empty");
#ifdef CINDER_HARNESS_REAL_FFI
    check_eq(cinder_harness_count("queue_matches_pending"), 1,
             "the restored order and start index reached PlayerService unchanged");
    const char* fixture = std::getenv("CINDER_HARNESS_FIXTURE");
    if (fixture && !std::strcmp(fixture, "1")) {
        // fixture.py saved [2, 3, 1] at index 1. Both players send the tail starting there.
        check_eq(count, skipped_first ? 1 : 2, "only the remaining tracks are handed over");
        check_eq(start, 0, "play starts on the first remaining song");
        char uri[1024];
        if (!skipped_first)
            check(cinder_harness_audio_queue_uri(0, uri, sizeof uri) > 0 &&
                  std::strstr(uri, "/harvest.flac"), "the SD song comes first");
        check(cinder_harness_audio_queue_uri(skipped_first ? 0 : 1, uri, sizeof uri) > 0 &&
              std::strstr(uri, "/atlas.flac"), "the internal song closes the queue");
    }
#else
    (void)skipped_first;
#endif
}

static void s_real_resume_play(void) {
    if (!playback_fixture()) return;
    tap_play_at(20000);
    cinder_harness_set_budget_ms(26000);
    cinder_harness_run();

    check(cinder_harness_count("cinder_audio_play_tracks") == 1,
          "one press of ▶ hands the saved queue to the player service");
    check_restored_queue();
    check(cinder_harness_count("cinder_audio_pause") == 0, "the first press is not a Pause");
#ifdef CINDER_ASYNC_PLAYER
    check_eq(cinder_harness_count("player_thread:cinder_audio_play_tracks"), 1,
             "…from the player's thread");
#endif
}

#ifdef CINDER_ASYNC_PLAYER
// A skip that never comes back: the thread is given up on, Cinder restarts, and the next one must
// hear that Sony's player was never let go.
static void s_real_stuck_player(void) {
    if (!playback_fixture()) return;
    cinder_harness_script_delay("cinder_audio_next_track", 100000);
    tap_play_at(20000);
    cinder_harness_key_at(22000, 106, 1);   // FF
    cinder_harness_key_at(22060, 106, 0);
    cinder_harness_set_budget_ms(45000);
    cinder_harness_run();
    check_eq(cinder_harness_count("ipc:restart"), 1, "a hung player call restarts Cinder");
    check_eq(cinder_harness_count("cinder_audio_shutdown"), 0, "with no further call into the player");
    char mark[16] = {};
    cinder_harness_fs_read("/tmp/cinder_ipc_restarted", mark, (int)sizeof mark - 1);
    check(std::strcmp(mark, "held") == 0, "and the mark says the player is still held");
}
#endif

// Before the first Play the service has no sequence. Next must start the remainder itself.
static void s_real_resume_skip(void) {
    if (!playback_fixture()) return;
    cinder_harness_key_at(20000, 106, 1);
    cinder_harness_key_at(20060, 106, 0);
    cinder_harness_set_budget_ms(26000);
    cinder_harness_run();
    check_eq(cinder_harness_count("cinder_audio_next_track"), 0,
             "no Next sent to an empty player service");
    check_eq(cinder_harness_count("cinder_audio_play_tracks"), 1,
             "Next starts the saved list from the following song");
    check_restored_queue(true);
}

// ── the alarm (alarm_stop.h) ─────────────────────────────────────────────────────────────────
// The harness's wall clock starts at 1756000000 and moves with virtual time, so an alarm two
// minutes on rings at about 80 s.
static std::string ambient_line();
static const long long ALARM_MS = 80000;
static void set_alarm(void) {
    const time_t at = 1756000000 + 120;
    struct tm lt;
    localtime_r(&at, &lt);
    char lines[64];
    std::snprintf(lines, sizeof lines, "alarm=1\nalarm_at=%02d:%02d\nvolume=90\n", lt.tm_hour, lt.tm_min);
    settings_append(lines);
}
// The jack's register as last written before `ms`: what was heard at.
static long long master_at(long long ms) {
    const int n = cinder_harness_count_between("cinder_codec_set_master_volume", 0, ms);
    return n ? cinder_harness_arg("cinder_codec_set_master_volume", n - 1) : -1;
}
#ifdef CINDER_APP5
static const long long ALARM_LEVEL = 40;   // v0.5's own, until the Volume slider says other
#else
static const long long ALARM_LEVEL = 90;   // v0.4 plays at the level there is
#endif

// Nothing has played and nothing waits to: g_playing is still the `true` it starts with.
static void s_real_alarm_nothing(void) {
    if (!real_ui_only()) return;
    healthy_device();
    off_cable();
    cinder_harness_fs_mkdir("/tmp");
    set_alarm();
    cinder_harness_set_budget_ms(ALARM_MS + 45000);
    cinder_harness_run();
#ifdef CINDER_APP5
    check(ambient_line().compare(0, 3, "0 0") != 0, "the soundscape is switched on");
    check_eq(master_at(ALARM_MS + 5000), ALARM_LEVEL, "at the alarm's volume");
    check_eq(master_at(ALARM_MS + 45000), 90, "never heard (no jack output here): the old level is back");
#else
    check(cinder_harness_count("cinder_audio_play") >= 1, "the player is told to play");
    check_eq(cinder_harness_count("cinder_audio_pause"), 0, "not to pause");
#endif
}

static void s_real_alarm_resume(void) {
    if (!playback_fixture()) return;
    set_alarm();
    cinder_harness_set_budget_ms(ALARM_MS + 45000);
    cinder_harness_run();
    check_eq(cinder_harness_count("cinder_audio_play_tracks"), 1, "the paused queue plays on");
    check(cinder_harness_first_ms("cinder_audio_play_tracks") > ALARM_MS - 5000, "at the alarm's time");
    check_restored_queue();
    check_eq(cinder_harness_count("cinder_audio_pause"), 0, "and is not paused");
    check_eq(master_at(cinder_harness_first_ms("cinder_audio_play_tracks") + 1), ALARM_LEVEL,
             "the level is written before the music starts");
    check_eq(master_at(ALARM_MS + 45000), 90, "the old level comes back when it is not heard");
}

static void s_real_alarm_playing(void) {
    if (!playback_fixture()) return;
    set_alarm();
    cinder_harness_script("cinder_audio_is_playing", 1);
    tap_play_at(20000);
    cinder_harness_set_budget_ms(ALARM_MS + 10000);
    cinder_harness_run();
    check_eq(cinder_harness_count("cinder_audio_play_tracks"), 1, "the listener's Play only");
    check(cinder_harness_first_ms("cinder_audio_play_tracks") < ALARM_MS, "well before the alarm");
    check_eq(cinder_harness_count("cinder_audio_pause"), 0, "no Pause");
    check_eq(master_at(ALARM_MS + 10000), 90, "and the volume stays");
}

// The volume limit holds for an alarm as for the buttons.
static void s_real_alarm_limit(void) {
    if (!playback_fixture()) return;
    settings_append("volume_limit=1\n");
    set_alarm();
    cinder_harness_script("cinder_volume_avls_threshold", 30);
    cinder_harness_set_budget_ms(ALARM_MS + 5000);
    cinder_harness_run();
    check_eq(cinder_harness_count("cinder_audio_play_tracks"), 1, "the alarm played");
    check_eq(master_at(ALARM_MS + 5000), 30, "no louder than the limit");
}

#ifdef CINDER_APP5
// Over Bluetooth there is no "set the volume": the headphones are stepped to the alarm's level,
// and only then does the music start. These never say where they are, so one step is all.
static void s_real_alarm_bt(void) {
    if (!playback_fixture()) return;
    settings_append("bt_on=1\nbt_volume127=100\n");
    set_alarm();
    cinder_harness_bt_set_radio(1);
    cinder_harness_bt_add_paired("WH-1000XM4", 0x91);
    cinder_harness_set_budget_ms(ALARM_MS + 10000);
    cinder_harness_run();
    const long long played = cinder_harness_first_ms("cinder_audio_play_tracks");
    check_eq(cinder_harness_count("cinder_audio_play_tracks"), 1, "the paused queue plays on");
    check(cinder_harness_count_between("BtXmit::SetVolumeDown", ALARM_MS - 5000, played) >= 1,
          "the headphones are turned down before the music starts");
    check_eq(cinder_harness_count("BtXmit::SetVolumeUp"), 0, "and never up");
}
#endif

#if defined(CINDER_APP5) && defined(CINDER_HARNESS_REAL_FFI)
static void s_real_welcome(void) {
    healthy_device();
    settings_append("home_screen=now_playing\n");
    cinder_harness_input_enable();
    cinder_harness_tap_at(16000, 360, 310);   // Huge on Welcome with an empty library
    cinder_harness_set_budget_ms(21000);
    cinder_harness_run();

    char prefs[4096] = {};
    // The virtual clock can reach shutdown while the real backend is still fsyncing.
    // Wait up to half a real second for the rename, without advancing virtual time.
    const struct timespec step = {0, 2000000};
    for (int i = 0; i <= 250; ++i) {
        cinder_harness_fs_read("/contents/cinder_v5.conf", prefs, sizeof prefs);
        if (std::strstr(prefs, "v5_size=huge\n") || i == 250) break;
        nanosleep(&step, nullptr);
    }
    check(std::strstr(prefs, "v5_intro=1\n"), "the first start was marked seen");
    check(std::strstr(prefs, "v5_size=huge\n"), "Welcome accepted the size choice");
}
#endif

// ── Night on a schedule, with the panel dark (owner, 2026-11-02) ─────────────────────────────
// The schedule flips the theme from the clock tick, and the shell carries that out like the
// switch: the backlight follows. With the panel dark it must not: a backlight apply there lights a
// screen the idle timer turned off, at night. Here the real UI does the clock maths from its own
// settings and the real shell carries the action out, so the whole path is the player's. No map
// needed: the settings are written here, so CI's real-UI job runs it too.
//
// The harness's wall clock starts at 01:46:40 UTC. The schedule runs 01:48 to 01:55: Night comes on
// 80 s in, with the panel dark since 30 s; a touch at 200 s wakes it, and the level it wakes to
// says which theme the UI held (DisplayService 1 = Night, 2 = day, 0 = off).
// The shell finds the backlight node with access(W_OK), and the harness keeps `access` real (see
// fakefs.cpp), so in every run the node is "missing" and set_backlight returns before doing anything:
// the theme levels and the wake restore are unreachable. cinder_backlight.conf's `path=` names the
// node directly, so point it at the node's real place in this run's tree.
static void backlight_node_reachable(void) {
    const char* node = "/sys/class/leds/lcd-backlight/brightness";
    cinder_harness_fs_write(node, "180\n");
    cinder_harness_fs_write("/sys/class/leds/lcd-backlight/max_brightness", "255\n");
    char real[1024];
    if (!cinder_harness_fs_resolve(node, "w", real, (int)sizeof real)) {
        check(false, "found the backlight node in this run's tree");
        return;
    }
    cinder_harness_fs_write("/contents/cinder_backlight.conf", (std::string("path=") + real + "\n").c_str());
}

static void s_real_night_dark(void) {
    if (!real_ui_only()) return;
    if (!seed_from_map(true)) return;
    off_cable();
    backlight_node_reachable();
    setenv("TZ", "UTC", 1);
    tzset();
    settings_append("night=0\nscreen_off=30\nbrightness=4\nnight_sched=1\nnight_from=108\nnight_until=115\n");
    cinder_harness_input_enable();
    cinder_harness_tap_at(200000, 240, 400);
    cinder_harness_set_budget_ms(220000);
    cinder_harness_run();

    const char* bl = "display:SetLCDBacklightBrightness";
    check(cinder_harness_count_between(bl, 25000, 79000) >= 1, "the panel went dark when idle");
    check_eq(cinder_harness_count_between(bl, 79000, 199000), 0,
             "Night coming on with the panel dark leaves the backlight alone");
    const int before_wake = cinder_harness_count_between(bl, 0, 200000);
    check(cinder_harness_count(bl) > before_wake, "the touch woke the panel");
    check_eq(cinder_harness_arg(bl, before_wake), 1,
             "it woke at the Night level: the schedule turned Night on while the panel was dark");
#ifdef CINDER_APP5
    // …and then below Sony's floor, by the root helper, at the Brightness row's step. Never by day.
    const char* dim = "system:/system/vendor/cinder/bin/cinder-power night4";
    check_eq(cinder_harness_count_between(dim, 0, 199000), 0, "not by day, nor on a dark panel");
    check(cinder_harness_count_between(dim, 199000, 220000) >= 1, "Night's backlight step was asked for");
#endif
}

// Day's two lowest steps look the same on Sony's driver, so v0.5 takes the first below its floor.
static void s_real_day_first_step(void) {
    if (!real_ui_only()) return;
    if (!seed_from_map(true)) return;
    backlight_node_reachable();
    settings_append("night=0\nnight_sched=0\nbrightness=1\n");
    cinder_harness_set_budget_ms(20000);
    cinder_harness_run();
    const int asked = cinder_harness_count("system:/system/vendor/cinder/bin/cinder-power day1");
#ifdef CINDER_APP5
    check(asked >= 1, "day's first step goes below Sony's floor");
#else
    check_eq(asked, 0, "v0.4 leaves the backlight at Sony's floor");
#endif
}

// ── a USB storage session, then ▶ (device, 2026-09-28) ───────────────────────────────────────
// Handing the volume to a PC closes the player (ClosePlayer), which costs PlayerService its
// sequence. The next ▶ must still find the queue to hand back, or it does nothing until a song is
// tapped. The stub scenario msc-cycle counts the shell's re-arm call; this one runs the re-arm in
// the real UI on the map's real queue and presses ▶ the way a person would.
static void msc_then_play(bool ask) {
    if (!playback_fixture(ask ? "" : "v5_usb_cable=storage\n")) return;
    plug_into_pc_at(10000);
    if (ask) cinder_harness_tap_at(16000, 240, 560);   // Use as USB storage
    cinder_harness_fs_write_at(90000, "/sys/class/power_supply/usb/online", "0\n");
    cinder_harness_fs_write_at(90000, "/sys/class/power_supply/usb/present", "0\n");
    cinder_harness_fs_write_at(90000, "/sys/class/android_usb/android0/state", "DISCONNECTED\n");
    // The panel went dark 30 s in, so the first touch only wakes it (a wake never presses).
    cinder_harness_tap_at(118000, 240, 400);
    tap_play_at(120000);
    cinder_harness_set_budget_ms(130000);
    cinder_harness_run();

    check_eq(cinder_harness_count("system:/system/vendor/cinder/bin/cinder-msc on"), 1,
             "the volume went to the PC once");
    check_eq(cinder_harness_count_between("system:/system/vendor/cinder/bin/cinder-msc on", 0, 16000),
             ask ? 0 : 1, "only automatic storage hands over before the tap");
    check(cinder_harness_count_between("system:/system/vendor/cinder/bin/cinder-msc off", 90000, 100000) >= 1,
          "and came back when the cable was pulled");
    check_eq(cinder_harness_count_between("cinder_audio_play_tracks", 100000, 130000), 1,
             "▶ after the session hands the queue back to the player service");
    check_restored_queue();
}

static void s_real_msc_then_play(void) { msc_then_play(false); }

#if defined(CINDER_APP5) && defined(CINDER_HARNESS_REAL_FFI)
static void s_real_usb_ask(void) { msc_then_play(true); }

static void s_real_usb_charge(void) {
    if (!playback_fixture("v5_usb_cable=charge\n")) return;
    plug_into_pc_at(10000);
    tap_play_at(20000);   // An Ask sheet would take this tap instead.
    cinder_harness_set_budget_ms(26000);
    cinder_harness_run();
    check_eq(cinder_harness_count("system:/system/vendor/cinder/bin/cinder-msc on"), 0,
             "Charge only keeps the drives on the player");
    check_eq(cinder_harness_count("cinder_audio_play_tracks"), 1,
             "Now Playing still takes the tap with the computer attached");
    check_restored_queue();
}
#endif

// ── Bluetooth from its own screen: tap the headphones to hang up, tap again to connect ───────
// The real UI owns the screen and the paired list the shell pushed into it; the real shell owns the
// radio. A row tap is the UI deciding "hang up" or "connect" from what the shell last told it, so
// both halves have to agree about which device is which and whether it is connected. The radio was
// on when the player was last used, so the boot reconnects the headphones by itself (19 s here) —
// the first tap therefore finds them connected. The first paired row spans y 240 in both layouts.
static void s_real_bt_tap_row(void) {
    if (!playback_fixture()) return;
    settings_append("bt_on=1\n");
    cinder_harness_bt_set_radio(1);
    cinder_harness_bt_add_paired("WH-1000XM4", 0x91);
    cinder_harness_tap_at(22000, 300, 764);   // Now Playing's Bluetooth button
#ifdef CINDER_APP5
    const int row = 200;   // v0.5's device card
#else
    const int row = 240;
#endif
    cinder_harness_tap_at(23000, 240, row);   // the connected headphones: hang up
    cinder_harness_tap_at(27000, 240, row);   // the same row, now idle: connect
    cinder_harness_set_budget_ms(29000);
    cinder_harness_run();

    check(cinder_harness_count_between("BtXmit::RequestLastDeviceConnection", 0, 22000) >= 1,
          "the boot reconnected the last headphones by itself");
    check_eq(cinder_harness_count_between("BtXmit::RequestDisconnection", 0, 23000), 0,
             "nothing hung up before the tap");
    check_eq(cinder_harness_count_between("BtXmit::RequestDisconnection", 23000, 27000), 1,
             "a tap on the connected row hangs up, once");
    check_eq(cinder_harness_count_between("BtXmit::RequestConnection", 27000, 29000), 1,
             "a tap on the same row, idle now, connects it again once");
    check_eq(cinder_harness_count("BtXmit::RequestDisconnection"), 1,
             "the second tap did not hang up again");
    check(cinder_harness_bt_radio_on(), "the radio stays on: hanging up is not the power switch");
}

// ── hagodaemon is not up: every Sony service client fails to build, for the whole run ────────
// The app must still boot, paint and shut down. This is the boot-race case that has soft-bricked
// this device before — a service that is not there yet must degrade a feature, never the Home app.
static void s_no_services(void) {
    healthy_device();
    cinder_harness_script("pst:BtCommonServiceClientFactory::CreateInstance", 0);
    cinder_harness_script("pst:BtTransmitterServiceClientFactory::CreateInstance", 0);
    cinder_harness_script("pst:UsbDeviceAudioPlayerServiceClientFactory::CreateInstance", 0);
    cinder_harness_set_budget_ms(20000);
    cinder_harness_run();

    check(cinder_harness_count("easel:OnForeground") == 1, "still reached Foreground");
    check(cinder_harness_count("cinder_render_tick") > 100, "still painting frames");
    check(cinder_harness_count("easel:OnFinalize") == 1, "shut down cleanly");
    check_eq(cinder_harness_count("BtCommon::GetBtStatus"), 0, "no status read without a client");
}

// ── the service arrives late (the defect class this project keeps hitting) ───────────────────
// The BtCommonServiceClient factory fails the first four times and then works. Anything the app
// only ever tried once during bring-up is lost for the life of the process; the fix was to keep
// asking. The assertion is that it did.
static void s_bt_late_service(void) {
    healthy_device();
    static const long long seq[] = {0, 0, 0, 0, 1};   // null, null, null, null, then live forever
    cinder_harness_script_seq("pst:BtCommonServiceClientFactory::CreateInstance", seq, 5);
    cinder_harness_bt_set_radio(1);
    cinder_harness_bt_add_paired("WH-1000XM4", 0x91);
    cinder_harness_set_budget_ms(60000);
    cinder_harness_run();

    check(cinder_harness_count("pst:BtCommonServiceClientFactory::CreateInstance") >= 5,
          "kept retrying the client after it failed to build");
    check(cinder_harness_count("BtCommon::GetBtStatus") >= 1,
          "read the radio once the service existed");
    check(cinder_harness_last_ms("BtCommon::GetBtStatus") > 10000,
          "still reading the radio late in the session");
}

// ── the radio is already on, the UI switch is not: the switch must follow the radio ──────────
static void s_bt_switch_follows_radio(void) {
    healthy_device();
    cinder_harness_bt_set_radio(1);
    cinder_harness_bt_add_paired("WH-1000XM4", 0x91);
    cinder_harness_set_budget_ms(30000);
    cinder_harness_run();

    check(cinder_harness_count("cinder_set_bt_on") >= 1, "the UI switch was reconciled");
    check_eq(cinder_harness_arg("cinder_set_bt_on", 0), 1, "reconciled to ON, matching the radio");
}

// ── the app must never jam its own connects ──────────────────────────────────────────────────
//
// THE BUG THIS EXISTS FOR (2026-08-26). `bt_reconnect_tick` armed `SetConnectRetryMode(true,…)` on
// the first tick after any drop — about a second after the radio came up. While that mode is armed
// the real transmitter REFUSES every connect request: rc=0, and nothing reaches the air. So from
// that moment the app could not connect to anything, and the user's own log showed three Devices-row
// taps in a row returning rc=0 while the ladder re-armed the jam between them. Reported as
// "pairing a new device works but connecting is hit and more often miss".
//
// Nothing off-device could see it, for two reasons this scenario also fixes: slots 6 and 7 shared
// one always-succeeds handler, and the retry mode was not modelled at all.
//
// The assertion is about a SEQUENCE, not a value: whatever else the app does, it must not be
// holding the retry mode on while it asks for a connection.
static void s_bt_never_jams_itself(void) {
    healthy_device();
    cinder_harness_bt_set_radio(1);
    cinder_harness_bt_add_paired("WH-1000XM4", 0x91);
    cinder_harness_set_budget_ms(60000);
    cinder_harness_run();

    check_eq(cinder_harness_count("BtXmit::SetConnectRetryMode"), 0,
             "never armed the retry mode (it refuses every connect while on)");
    check_eq(cinder_harness_bt_retry_mode(), 0, "left the radio's retry mode off");
    check(cinder_harness_bt_connected() == 1, "the paired device is connected by the end");
}

// ── …and it must CLEAR a retry mode someone else left armed ──────────────────────────────────
// The mode is service state and sticky: it outlives the process. A probe session, or a Cinder from
// before the fix, leaves the radio refusing every connect. An app that only ever avoids arming it
// would come up, ask politely, be refused, and never work out why.
static void s_bt_clears_a_stale_jam(void) {
    healthy_device();
    cinder_harness_bt_set_radio(1);
    cinder_harness_bt_set_retry_mode(1);          // someone else left it armed
    cinder_harness_bt_add_paired("WH-1000XM4", 0x91);
    cinder_harness_set_budget_ms(60000);
    cinder_harness_run();

    check(cinder_harness_count("BtXmit::GetConnectRetryMode") >= 1,
          "asked the service what the mode really was rather than assuming");
    check_eq(cinder_harness_bt_retry_mode(), 0, "cleared the stale jam");
    check(cinder_harness_bt_connected() == 1, "and then actually connected");
}

// ── the ladder must not ask while the radio is already asking ────────────────────────────────
// A connect request issued while a page is on the air comes back rc=0 — measured on device, and
// benign in itself, but the ladder read that refusal as "wrong device" and jumped to naming one on
// evidence that said nothing about which device was right. `GetAvSrcConnectionStatus` == 3 is the
// radio saying "already trying"; the ladder stands aside for it, up to a bounded number of times so
// a wedged status cannot silence it for good.
static void s_bt_waits_for_a_page_in_flight(void) {
    healthy_device();
    cinder_harness_bt_set_radio(1);
    cinder_harness_bt_add_paired("WH-1000XM4", 0x91);
    // Hold the fake radio in "connecting" for the whole run. Nothing can ever link, so any connect
    // the app makes is one it should have deferred.
    cinder_harness_script("BtXmit::GetAvSrcConnectionStatus", 3);
    cinder_harness_set_budget_ms(90000);
    cinder_harness_run();

    check(cinder_harness_count("BtXmit::GetAvSrcConnectionStatus") >= 1,
          "asked the radio whether it was already trying");
    // The wait is capped at 30 s, so a handful of attempts do get through — that is deliberate, a status
    // stuck at 3 must not mean silence. What must not happen is a request every time round.
    check_range(cinder_harness_count("BtXmit::RequestLastDeviceConnection")
                  + cinder_harness_count("BtXmit::RequestConnection"),
                0, 3, "stood aside for the page already in flight");
}

// ── a Devices tap while a page is on the air ─────────────────────────────────────────────────
// 2026-09-15 on the device: 24 taps on the headphones' row in 21 s, 23 of them refused
// `RequestConnection rc=0`, the busy refusal the ladder already stands aside for. The tap path never
// asked, so every tap requested into the page, was refused, and nothing kept the device the user
// wanted. The tap must hand its request to the ladder instead, which asks for THAT device once the
// page ends. (Against the old tap path this fails its first check with five refused requests.)
//
// The tap now ends the page first (bt-tap-cancels-page). This is the radio that will not let go of
// it: the wait is still there underneath, and it is the same wait.
static void s_bt_tap_waits_for_the_page(void) {
    healthy_device();
    cinder_harness_bt_set_radio(1);
    cinder_harness_bt_add_paired("WH-1000XM4", 0x91);   // row 0
    cinder_harness_bt_add_paired("WONDERBOOM", 0x92);   // row 1, the one tapped
    cinder_harness_bt_page_until(40000);
    cinder_harness_script("BtXmit::RequestCancelConnection", 0);
    cinder_harness_input_enable();
    cinder_harness_script("cinder_tap", 28 /* CINDER_ACT_BT_CONNECT_DEVICE */);
    cinder_harness_script("cinder_pending_bt_device", 1);
    for (int i = 0; i < 5; i++)
        cinder_harness_tap_at(20000 + i * 400, 240, 400);   // impatient, like the real log
    cinder_harness_set_budget_ms(60000);
    cinder_harness_run();

    check(cinder_harness_count_between("cinder_tap", 20000, 23000) >= 1, "the taps reached carry_out");
    check_eq(cinder_harness_count_between("BtXmit::RequestConnection", 20000, 40000), 0,
             "no connect was asked into the page");
    check(cinder_harness_count_between("BtXmit::RequestConnection", 40000, 43000) >= 1,
          "the device was asked for within a few seconds of the page ending");
    check_eq(cinder_harness_arg("BtXmit::RequestConnection", 0), 1,
             "…and it was the device that was tapped");
    check(cinder_harness_bt_connected() == 1, "and it connected");
    check_range(cinder_harness_count("BtXmit::RequestCancelConnection"), 1, 3,
                "a radio that keeps its page is not asked to drop it for ever");
}

// ── Connect and Pair go ahead of the player's own search ─────────────────────────────────────
// 2026-12-30 on an NW-ZX300: one pair of headphones paired and switched off, a second pair being set
// up. The ladder's page for the first held the radio for 42 s at a time. Pairing was refused for 23 s
// (some 40 taps) until the page ended; two seconds later the ladder paged again, and Connect waited 63 s.
static void bt_two_headphones(void) {
    healthy_device();
    cinder_harness_bt_set_radio(1);
    cinder_harness_bt_add_paired("Switched off", 0x91);   // row 0, and the one the ladder asks for
    cinder_harness_bt_set_away(0x91);
    cinder_harness_input_enable();
}

static void s_bt_tap_cancels_the_page(void) {
    bt_two_headphones();
    cinder_harness_bt_add_paired("Here", 0x92);           // row 1, the one tapped
    cinder_harness_script("cinder_tap", 28 /* CINDER_ACT_BT_CONNECT_DEVICE */);
    cinder_harness_script("cinder_pending_bt_device", 1);
    for (int i = 0; i < 3; i++) cinder_harness_tap_at(20000 + i * 150, 240, 400);
    cinder_harness_set_budget_ms(40000);
    cinder_harness_run();

    check_eq(cinder_harness_count_between("BtXmit::RequestLastDeviceConnection", 0, 20000), 1,
             "the ladder was searching for the other headphones");
    check_eq(cinder_harness_count("BtXmit::RequestCancelConnection"), 1, "the tap ended that search, once");
    check_eq(cinder_harness_count_between("BtXmit::RequestConnection", 20000, 23000), 1,
             "the tapped device was asked for within 3 s, once");
    check_eq(cinder_harness_arg("BtXmit::RequestConnection", 0), 1, "…and not refused");
    check(cinder_harness_bt_connected() == 1, "and it connected");
}

// A repeat tap is ignored only while there is a page to wait for. Refused with nothing on the air, the
// ladder asks again after 2 s and then backs off: a second tap must not sit that out.
static void s_bt_tap_again_asks_again(void) {
    healthy_device();
    cinder_harness_bt_set_radio(1);
    cinder_harness_bt_add_paired("WH-1000XM4", 0x91);
    cinder_harness_input_enable();
    static const long long answers[] = {0, 0, 1};       // the first tap, the ladder's look, then yes
    cinder_harness_script_seq("BtXmit::RequestConnection", answers, 3);
    cinder_harness_script("cinder_tap", 28 /* CINDER_ACT_BT_CONNECT_DEVICE */);
    cinder_harness_script("cinder_pending_bt_device", 0);
    cinder_harness_tap_at(5000, 240, 400);              // before the ladder's own first attempt
    cinder_harness_tap_at(9000, 240, 400);
    cinder_harness_set_budget_ms(20000);
    cinder_harness_run();

    check_eq(cinder_harness_count_between("BtXmit::RequestConnection", 4000, 8500), 2,
             "the tap was refused, and so was the ladder's look after it");
    check_eq(cinder_harness_count_between("BtXmit::RequestConnection", 8500, 9500), 1, "the second tap asked at once");
    check(cinder_harness_bt_connected() == 1, "and it connected");
}

// The page may be for the very device the user taps, switched on a moment ago. It will find it:
// ending it would only start the search over.
static void s_bt_tap_keeps_its_own_page(void) {
    bt_two_headphones();
    cinder_harness_script("cinder_tap", 28 /* CINDER_ACT_BT_CONNECT_DEVICE */);
    cinder_harness_script("cinder_pending_bt_device", 0);
    cinder_harness_tap_at(20000, 240, 400);
    cinder_harness_set_budget_ms(30000);
    cinder_harness_run();

    check_eq(cinder_harness_count("BtXmit::RequestLastDeviceConnection"), 1, "the ladder was searching for it");
    check(cinder_harness_count_between("cinder_tap", 20000, 21000) >= 1, "the tap reached carry_out");
    check_eq(cinder_harness_count("BtXmit::RequestCancelConnection"), 0, "its own search goes on");
}

static void s_bt_pair_cancels_the_page(void) {
    bt_two_headphones();
    cinder_harness_bt_set_pairable("New", 0x93);
    static const long long taps[] = {31 /* CINDER_ACT_BT_SCAN_TOGGLE */, 32 /* CINDER_ACT_BT_PAIR_DEVICE */,
                                     32, 32, 28 /* CINDER_ACT_BT_CONNECT_DEVICE */};
    cinder_harness_script_seq("cinder_tap", taps, 5);
    cinder_harness_script("cinder_pending_bt_device", 0);   // the found row, then the new paired row
    // At 30 s the ladder looks again, finds the page still up and puts itself off by 5 s: without the
    // hold it pages 1 s after the pairing below.
    cinder_harness_state_set_at(28900, "bt_scanning", 1);
    cinder_harness_tap_at(29000, 240, 400);
    for (int i = 0; i < 3; i++) cinder_harness_tap_at(34000 + i * 150, 240, 400);
    cinder_harness_tap_at(50000, 240, 400);
    cinder_harness_set_budget_ms(57000);
    cinder_harness_run();

    check_eq(cinder_harness_count_between("BtXmit::RequestLastDeviceConnection", 0, 34000), 1,
             "the ladder was searching for the other headphones");
    check(cinder_harness_count_between("BtCommon::SetSearchMode", 29000, 30000) >= 1, "the scan started");
    check_eq(cinder_harness_count_between("BtXmit::RequestCancelConnection", 34000, 35000), 1,
             "Pair ended that search, once");
    check_eq(cinder_harness_count_between("BtCommon::Pairing", 34000, 37000), 1, "Pairing went out within 3 s, once");
    check_eq(cinder_harness_arg("BtCommon::Pairing", 0), 1, "…and was not refused");
    const long long paired = cinder_harness_first_ms("BtCommon::Pairing");
    check_eq(cinder_harness_count_between("BtXmit::RequestLastDeviceConnection", paired, paired + 9000), 0,
             "the ladder leaves the radio alone right after a pairing");
    check(cinder_harness_count_between("BtXmit::RequestLastDeviceConnection", paired + 9000, 50000) >= 1,
          "…and searches again later");
    check_eq(cinder_harness_count_between("BtXmit::RequestConnection", 50000, 53000), 1,
             "Connect on the new device goes ahead of that search too");
    check(cinder_harness_bt_connected() == 1, "and it connected");
}

// ── receiver mode drops what was still waiting for the radio ─────────────────────────────────
// A radio that will not let go of its page (cancel scripted 0) holds a Pair or a Connect queued
// while the player switches to Bluetooth receiver mode.
static void rx_queued_fixture(void) {
    bt_two_headphones();
    cinder_harness_bt_set_pairable("New", 0x93);
    cinder_harness_script("BtXmit::RequestCancelConnection", 0);
    cinder_harness_rx_service_enable(1);
    cinder_harness_state_set("rx_on", 0);
    cinder_harness_set_budget_ms(100000);
}
static void queue_a_pair(void) {
    static const long long taps[] = {31 /* CINDER_ACT_BT_SCAN_TOGGLE */, 32 /* CINDER_ACT_BT_PAIR_DEVICE */};
    cinder_harness_script_seq("cinder_tap", taps, 2);
    cinder_harness_script("cinder_pending_bt_device", 0);
    cinder_harness_state_set_at(28900, "bt_scanning", 1);
    cinder_harness_tap_at(29000, 240, 400);
    cinder_harness_tap_at(30000, 240, 400);
}
static void check_nothing_went_out(void) {
    check_eq(cinder_harness_count("BtCommon::Pairing"), 0, "the queued Pairing never went out");
    check_eq(cinder_harness_count("BtXmit::RequestConnection"), 0, "nor any connect to a named device");
}

static void s_rx_drops_queued_pair(void) {
    rx_queued_fixture();
    queue_a_pair();
    cinder_harness_state_set_at(32000, "rx_on", 1);
    cinder_harness_state_set_at(80000, "rx_on", 0);
    cinder_harness_run();

    check(cinder_harness_count_between("BtXmit::RequestCancelConnection", 30000, 31000) >= 1,
          "the Pair was queued behind the page");
    check(cinder_harness_count("rx:RequestStartConnectWait") >= 1, "receiver mode was entered");
    check_nothing_went_out();
}

static void s_rx_drops_queued_nfc(void) {
    rx_queued_fixture();
    cinder_harness_nfc_tap_at(30000, 0x93);
    cinder_harness_state_set_at(32000, "rx_on", 1);
    cinder_harness_state_set_at(80000, "rx_on", 0);
    cinder_harness_run();

    check(cinder_harness_count_between("BtXmit::RequestCancelConnection", 30000, 31000) >= 1,
          "the tap's Pair was queued behind the page");
    check(cinder_harness_count("rx:RequestStartConnectWait") >= 1, "receiver mode was entered");
    check_nothing_went_out();
}

// Row 1's Connect is queued, then the role changes twice over. The ladder may search again
// afterwards; it must not ask for row 1.
static void s_rx_drops_queued_connect(void) {
    rx_queued_fixture();
    cinder_harness_bt_add_paired("Here", 0x92);
    cinder_harness_script("cinder_tap", 28 /* CINDER_ACT_BT_CONNECT_DEVICE */);
    cinder_harness_script("cinder_pending_bt_device", 1);
    cinder_harness_tap_at(20000, 240, 400);
    cinder_harness_state_set_at(22000, "rx_on", 1);
    cinder_harness_state_set_at(30000, "rx_on", 0);
    cinder_harness_state_set_at(36000, "rx_on", 1);
    cinder_harness_state_set_at(70000, "rx_on", 0);
    cinder_harness_run();

    check(cinder_harness_count_between("cinder_tap", 20000, 21000) >= 1, "the tap reached carry_out");
    check_eq(cinder_harness_count("rx:RequestStartConnectWait") >= 2, 1, "receiver mode was entered twice");
    check_eq(cinder_harness_count("BtXmit::RequestConnection"), 0, "the queued connect was never replayed");
}

// Asked for DURING receiver mode: refused, not queued. Asked for after it: works as ever.
static void s_rx_refuses_pair_and_connect(void) {
    healthy_device();
    cinder_harness_bt_set_radio(1);
    cinder_harness_bt_add_paired("Here", 0x92);
    cinder_harness_bt_set_away(0x92);                     // off until receiver mode is over
    cinder_harness_bt_set_pairable("New", 0x93);
    cinder_harness_input_enable();
    cinder_harness_rx_service_enable(1);
    cinder_harness_state_set("rx_on", 0);
    cinder_harness_state_set_at(5000, "rx_on", 1);
    static const long long taps[] = {28 /* connect */, 31 /* scan */, 32 /* pair */,
                                     31, 32, 28};
    cinder_harness_script_seq("cinder_tap", taps, 6);
    cinder_harness_script("cinder_pending_bt_device", 0);
    cinder_harness_tap_at(15000, 240, 400);
    cinder_harness_state_set_at(15900, "bt_scanning", 1);
    cinder_harness_tap_at(16000, 240, 400);
    cinder_harness_tap_at(17000, 240, 400);
    cinder_harness_nfc_tap_at(20000, 0x93);
    cinder_harness_state_set_at(30000, "rx_on", 0);
    cinder_harness_state_set_at(89900, "bt_scanning", 1);
    cinder_harness_tap_at(90000, 240, 400);
    cinder_harness_tap_at(91000, 240, 400);
    cinder_harness_tap_at(100000, 240, 400);
    cinder_harness_set_budget_ms(110000);
    cinder_harness_run();

    check_eq(cinder_harness_count_between("cinder_tap", 15000, 18000) >= 3, 1, "the taps reached carry_out");
    check_eq(cinder_harness_count_between("BtXmit::RequestConnection", 0, 30000), 0, "no connect in receiver mode");
    check_eq(cinder_harness_count_between("BtCommon::Pairing", 0, 30000), 0, "no pairing in receiver mode");
    check_eq(cinder_harness_count_between("BtCommon::Pairing", 90000, 100000), 1, "Pair works afterwards");
    check(cinder_harness_count_between("BtXmit::RequestConnection", 100000, 105000) >= 1, "so does Connect");
    check(cinder_harness_bt_connected() == 1, "and it connected");
}

// The switch turned on just before receiver mode: the connect that follows the radio up is not made.
// The radio is scripted never to report up, so that connect is due when bt_up_tick's 3 s run out.
static void s_rx_radio_up_does_not_connect(void) {
    healthy_device();
    cinder_harness_bt_add_paired("Here", 0x92);
    cinder_harness_script("BtCommon::GetBtStatus", 7);
    cinder_harness_input_enable();
    cinder_harness_rx_service_enable(1);
    cinder_harness_state_set("rx_on", 0);
    cinder_harness_state_set("bt_on", 0);
    cinder_harness_script("cinder_tap", 26 /* CINDER_ACT_BT_TOGGLE */);
    cinder_harness_state_set_at(20000, "bt_on", 1);
    cinder_harness_tap_at(20000, 240, 400);
    cinder_harness_state_set_at(20500, "rx_on", 1);
    cinder_harness_set_budget_ms(30000);
    cinder_harness_run();

    check(cinder_harness_count("BtCommon::SetRfOnOff") >= 1, "the switch powered the radio");
    check_range(cinder_harness_first_ms("rx:RequestStartConnectWait"), 20500, 23000,
                "receiver mode was entered before the radio's time ran out");
    check_eq(cinder_harness_count("BtXmit::RequestLastDeviceConnection"), 0, "no connect to the last headphones");
}

// The radio off and on again drops a queued Pair (bt_pair_tick; true before receiver mode's drop).
static void s_bt_radio_cycle_drops_pair(void) {
    rx_queued_fixture();
    queue_a_pair();
    cinder_harness_state_set_at(32000, "bt_on", 0);
    cinder_harness_state_set_at(36000, "bt_on", 1);
    cinder_harness_run();

    check(cinder_harness_count_between("BtXmit::RequestCancelConnection", 30000, 31000) >= 1,
          "the Pair was queued behind the page");
    check_eq(cinder_harness_count("BtCommon::Pairing"), 0, "it did not survive the radio");
}

// ── the switch off and straight back on ──────────────────────────────────────────────────────
// 2026-09-16 on the device: headphones connected, Bluetooth switched off and on 0.6 s apart. Nothing
// re-read the peer in between — the name was still set, so the steady-state throttle skipped the
// read — the headphones were back before anyone looked, and the route never saw the drop. So the
// connect edge (volume listener, volume walk, enhanced mode) never ran on the new link and the
// rocker stopped reaching the headphones. The switch going off IS the drop; the route must say so
// at once, and the link that follows must be a new one.
static void s_bt_quick_toggle_is_a_new_link(void) {
    healthy_device();
    cinder_harness_bt_set_radio(1);
    cinder_harness_bt_add_paired("WH-1000XM4", 0x91);
    cinder_harness_input_enable();
    cinder_harness_script("cinder_tap", 26 /* CINDER_ACT_BT_TOGGLE */);
    // The navigator flips its switch before it hands over the action, so the state lands with the tap.
    cinder_harness_state_set_at(18000, "bt_on", 0);
    cinder_harness_tap_at(18000, 240, 400);
    cinder_harness_state_set_at(18600, "bt_on", 1);
    cinder_harness_tap_at(18600, 240, 400);
    cinder_harness_set_budget_ms(40000);
    cinder_harness_run();

    check(cinder_harness_bt_connected() == 1, "the headphones connected");
    check_eq(cinder_harness_count_between("cinder_tap", 18000, 19000), 2, "both taps reached carry_out");
    const int before = cinder_harness_count_between("cinder_set_bt_route", 0, 18000);
    check(before >= 1 && cinder_harness_arg("cinder_set_bt_route", before - 1) == 1,
          "the route was on Bluetooth before the switch");
    check(cinder_harness_count_between("cinder_set_bt_route", 18000, 18600) == 1
              && cinder_harness_arg("cinder_set_bt_route", before) == 0,
          "switching off moved the route to the jack at once");
    check(cinder_harness_count_between("cinder_set_bt_route", 18600, 40000) >= 1
              && cinder_harness_arg("cinder_set_bt_route", before + 1) == 1,
          "the link that came back was a new one (the connect edge ran)");
}

// The radio takes ~0.9 s to come up and the switch is on the render thread: the screen keeps
// painting while it does, and the connect still goes out (a 998 ms frozen screen, 11-30).
static void s_bt_radio_up_paints(void) {
    healthy_device();
    cinder_harness_script("BtCommon::GetBtStatus", 7);   // never reports up: the longest wait
    cinder_harness_bt_add_paired("WH-1000XM4", 0x91);
    cinder_harness_input_enable();
    cinder_harness_script("cinder_tap", 26 /* CINDER_ACT_BT_TOGGLE */);
    cinder_harness_state_set_at(18000, "bt_on", 1);
    cinder_harness_tap_at(18000, 240, 400);
    cinder_harness_set_budget_ms(26000);
    cinder_harness_run();
    const int frames = cinder_harness_count_between("cinder_render_tick", 18050, 18850);
    std::printf("  .... %d frames in the 0.8 s after the switch\n", frames);
    check_range(frames, 30, 100, "the screen paints while the radio comes up");
    check(cinder_harness_count_between("BtXmit::RequestLastDeviceConnection", 18000, 22000) >= 1,
          "the connect is asked for once the wait is over");
}

// ── a route change that switches the sound profile re-applies the chain ──────────────────────
// R5: each output (jack, Bluetooth, USB-DAC) remembers which sound profile it uses, and the UI swaps
// the live one inside cinder_set_bt_route. The shell's half is to ask cinder_take_profile_apply()
// and push the chain when it says a swap happened — on the DISCONNECT edge too, which before R5
// re-applied nothing at all (the jack would have gone on playing the headphones' tuning).
static void profile_route_run(int switches) {
    healthy_device();
    cinder_harness_bt_set_radio(1);
    cinder_harness_bt_add_paired("WH-1000XM4", 0x91);
    cinder_harness_input_enable();
    cinder_harness_script("cinder_tap", 26 /* CINDER_ACT_BT_TOGGLE */);
    cinder_harness_script("cinder_take_profile_apply", switches);
    cinder_harness_state_set_at(18000, "bt_on", 0);
    cinder_harness_tap_at(18000, 240, 400);     // Bluetooth off: the route falls back to the jack
    cinder_harness_set_budget_ms(26000);
    cinder_harness_run();
}

static void s_profile_follows_the_route(void) {
    profile_route_run(1);
    check(cinder_harness_bt_connected() == 0, "the headphones are gone");
    const int routes = cinder_harness_count("cinder_set_bt_route");
    check(routes >= 2 && cinder_harness_arg("cinder_set_bt_route", routes - 1) == 0,
          "the route went to Bluetooth and came back to the jack");
    check(cinder_harness_count_between("cinder_take_profile_apply", 18000, 19000) >= 1,
          "the disconnect edge asked whether the profile switched");
    // The selector and the BT-effect flag are the two calls the chain apply never caches, so they
    // are the ones that prove apply_sound_fn ran on this edge.
    check(cinder_harness_count_between("cinder_effects_set_tone_system", 18000, 19000) >= 1,
          "the jack's profile was pushed at the DSP on disconnect");
    check(cinder_harness_count_between("cinder_effects_is_dsee_hx_on", 18000, 19000) >= 1,
          "…and read back afterwards");
    check(cinder_harness_before("cinder_effects_set_tone_system", "cinder_effects_is_dsee_hx_on") == 1,
          "the read-back never runs ahead of the apply");
}

// #43: losing the sink rebuilds the jack's chain whether or not a profile changed, so the
// disconnect edge re-asserts it and reads it back every time — as the connect edge always has.
static void s_profile_same_on_both_outputs(void) {
    profile_route_run(0);
    check(cinder_harness_count("cinder_take_profile_apply") >= 2, "both edges asked");
    check(cinder_harness_count_between("cinder_effects_set_tone_system", 18000, 19000) >= 1,
          "the disconnect edge re-applies the chain with no profile switch");
    check(cinder_harness_count_between("cinder_effects_is_dsee_hx_on", 18000, 19000) >= 1,
          "…and reads it back for the log");
    check(cinder_harness_before("cinder_effects_set_tone_system", "cinder_effects_is_dsee_hx_on") == 1,
          "the read-back never runs ahead of the apply");
}

// ── the codec preference reaches a radio restored at boot ────────────────────────────────────
// 2026-09-16 on the device: the saved codec was sent at 3.3 s with the radio still OFF, the radio was
// restored at 9.5 s, and the headphones connected themselves at 16.3 s — before the ladder's first
// attempt, the only thing that sent the preference again. That link stuttered until a manual toggle
// (which does send it). The radio must get the preference as soon as it is seen up.
static void s_bt_codec_follows_the_radio_up(void) {
    healthy_device();
    cinder_harness_script("cinder_settings_load", 4);   // the file carried bt_on
    cinder_harness_state_set("bt_on", 1);
    cinder_harness_bt_set_radio(0);                    // off at boot, so the frame loop restores it
    cinder_harness_bt_add_paired("WH-1000XM4", 0x91);
    cinder_harness_bt_self_connect_at(8000);           // ~7 s after the restore, as measured
    cinder_harness_set_budget_ms(30000);
    cinder_harness_run();

    const long long rf_on = cinder_harness_first_ms("BtCommon::SetRfOnOff");
    const long long link = cinder_harness_first_ms("cinder_set_bt_route");
    check(rf_on >= 0 && cinder_harness_arg("BtCommon::SetRfOnOff", 0) == 1, "the radio was restored");
    check(link > rf_on && cinder_harness_bt_connected() == 1, "the headphones connected themselves");
    check(cinder_harness_count_between("BtXmit::SetLdacSoundQuality", rf_on, link) >= 1,
          "the LDAC quality reached the radio after it came up and before that link");
}

// ── a Disconnect tap must show on screen promptly ────────────────────────────────────────────
// 2026-09-16: Disconnect tapped at 230.8 s; the read straight after the call still named the
// headphones (the hang-up lands about a second later), and with a device named the peer read is
// throttled to 30 s. The screen said connected until the user tapped again at 238.7 s.
static void s_bt_disconnect_shows_promptly(void) {
    healthy_device();
    cinder_harness_bt_set_radio(1);
    cinder_harness_bt_add_paired("WH-1000XM4", 0x91);
    cinder_harness_bt_disconnect_lag(700);
    cinder_harness_input_enable();
    cinder_harness_script("cinder_tap", 27 /* CINDER_ACT_BT_DISCONNECT */);
    cinder_harness_tap_at(20000, 240, 400);
    cinder_harness_set_budget_ms(40000);
    cinder_harness_run();

    check_eq(cinder_harness_count_between("BtXmit::RequestDisconnection", 20000, 21000), 1,
             "the tap hung up once");
    check_eq(cinder_harness_bt_connected(), 0, "the headphones are disconnected");
    const int before = cinder_harness_count_between("cinder_set_bt_route", 0, 20000);
    check(before >= 1 && cinder_harness_arg("cinder_set_bt_route", before - 1) == 1,
          "the route was on Bluetooth before the tap");
    check(cinder_harness_count_between("cinder_set_bt_route", 20000, 22500) >= 1
              && cinder_harness_arg("cinder_set_bt_route", before) == 0,
          "the route (and the screen) followed within 2.5 s");
}

// ── an idle radio reports 3, and 3 is not a connection ───────────────────────────────────────
// `GetBtStatus` reaches 3 with nothing on the other end (measured 0.61 s after powering an idle
// radio). The route used to be `st == 3`, so it flipped to BLUETOOTH the moment the radio came up:
// the volume rocker left the jack with no sink to drive, and the reconnect-edge cascade fired
// against thin air — then did NOT fire when a device really connected, because the flag was already
// set. The address is the link.
static void s_bt_idle_radio_is_not_a_link(void) {
    healthy_device();
    cinder_harness_bt_set_radio(1);               // radio up, NOTHING paired, so nothing can connect
    cinder_harness_set_budget_ms(30000);
    cinder_harness_run();

    check(cinder_harness_count("BtCommon::GetBtStatus") >= 1, "the radio was polled");
    check_eq(cinder_harness_bt_connected(), 0, "nothing is connected");
    check_eq(cinder_harness_count("cinder_set_bt_route"), 0,
             "the volume route never moved to Bluetooth with no peer");
}

// ── PR #4: the idle Bluetooth poll must back off ─────────────────────────────────────────────
// Before it did, four services were polled at ~2 Hz for the entire life of the process — a binder
// round trip every half second into a radio that had not changed state in an hour. The numbers
// below are the measured behaviour of the current code, pinned so a regression is a test failure
// rather than a battery complaint six weeks later.
static void s_bt_idle_poll_rate(void) {
    healthy_device();
    cinder_harness_set_budget_ms(120000);
    cinder_harness_run();   // radio off, nothing paired, nothing playing — the idle case

    int early = cinder_harness_count_between("BtCommon::GetBtStatus", 0, 30000);
    int late  = cinder_harness_count_between("BtCommon::GetBtStatus", 90000, 120000);
    std::printf("  .... GetBtStatus: %d calls in the first 30s, %d in the last 30s\n", early, late);
    check(late <= early, "the radio poll does not speed up as the session goes on");
    check_range(late, 0, 6, "at most one radio read every 5s once the radio is known down");

    int np = cinder_harness_count_between("cinder_audio_current_uri", 90000, 120000);
    std::printf("  .... cinder_audio_current_uri: %d calls in the last 30s\n", np);
    check_range(np, 0, 4, "now-playing does not round-trip the binder on every poll while idle");
}

// ── bring-up that never completes must not freeze the rest of the app ────────────────────────
// The library DB will not open, ever. deferred_up retries forever and `g_deferred_done` never
// becomes true — and until 2026-08-24 that meant the deferred-init block WAS the frame loop for
// the life of the process: StopBootAnimation() (a framework call, each one logged and fflush'ed to
// /contents) sixty times a second, and everything below the `continue` frozen — the idle
// screen-off, the auto power-off, the sleep timer, the battery gauge, and input_pump. A device
// that could not open its library sat lit, deaf and burning until the battery was flat.
//
// This scenario is how that was found, and it is here so it cannot come back.
static void s_stalled_bringup(void) {
    cinder_harness_script("cinder_frames_presented", 1);
    cinder_harness_script("cinder_render_init", 0);
    cinder_harness_script("cinder_db_open", -1);        // never opens
    cinder_harness_set_budget_ms(3600000);
    cinder_harness_run();

    check(cinder_harness_count("cinder_render_tick") > 100, "still painting");
    // The DB retry BACKS OFF now, and this check used to assert the opposite (">= 30 in the
    // minute, paced at ~1 Hz"). MEASURED on device 2026-08-26 (checklist 2D.2): with
    // /db/MTPDB.dat renamed away, a flat 1 Hz meant an sqlite open against a missing file every
    // second for the life of the boot, and 61 KB of log in ten minutes. A database that is not
    // there at second 60 will not be there at second 61; the transient-mount race this retry
    // exists for resolves in the first seconds, which the early fast attempts still cover.
    //
    // So: a handful in the window, and never ZERO — backing off must not become giving up, because
    // the whole point of the retry is that a late mount still gets picked up.
    int db_tries = cinder_harness_count_between("cinder_db_open", 60000, 120000);
    std::printf("  .... cinder_db_open: %d attempts in the 60-120s window (was ~60)\n", db_tries);
    check_range(db_tries, 1, 8, "the DB retry backs off, but has not given up");

    // The whole point: the last minute must look like a running app, not like a boot that never
    // ended. Ranges rather than exact counts — the pacing is wall-clock, not frame-counted.
    int anim = cinder_harness_count_between("easel:StopBootAnimation", 60000, 120000);
    std::printf("  .... StopBootAnimation: %d calls in the last 60s (was ~3800)\n", anim);
    check_range(anim, 0, 20, "the boot-animation re-kill backs off instead of running every frame");

    check(cinder_harness_count_between("cinder_get_screen_off_s", 60000, 120000) >= 30,
          "housekeeping runs: the idle screen-off is still being evaluated");
    check(cinder_harness_count_between("cinder_sleep_should_pause", 60000, 120000) >= 30,
          "housekeeping runs: the sleep timer is still being evaluated");
    check(cinder_harness_count("cinder_set_battery") >= 1,
          "housekeeping runs: the battery gauge still reaches the status bar");

    // …and it has to stay QUIET while it does. Every line here is an fflush to /contents, and a
    // bring-up that never completes is a state the device can sit in for a day: the retry itself
    // logged 3,571 copies of "DB unavailable" an hour, and the boot-animation re-kill kept calling
    // into the framework every five seconds for ever. Both are bounded now.
    int lines = cinder_harness_count_between("log", 600000, 3600000);
    std::printf("  .... %d log lines over the last 50 minutes of a stalled boot\n", lines);
    check_range(lines, 0, 60, "a device stuck like this does not fill its flash with the news");
}

// The library build on its own thread (v0.5's default; v0.4 with /contents/cinder_async_library):
// frames keep coming while it runs, and neither input nor any Sony call comes earlier than after it.
// Until 11-30 the loop called bring-up settled during the build, and post_up's EQ and sound chain
// went to Sony services that were not connected yet.
static void s_async_library(void) {
    healthy_device();
    cinder_harness_fs_write("/contents/cinder_async_library", "");
    cinder_harness_script_delay("cinder_db_open", 6000);
    cinder_harness_input_enable();
    cinder_harness_set_budget_ms(40000);
    cinder_harness_run();

    const long long open = cinder_harness_first_ms("cinder_db_open");
    const long long audio = cinder_harness_first_ms("cinder_audio_init");
    std::printf("  .... open asked %lld ms, audio %lld ms\n", open, audio);
    check(open >= 0 && audio >= open + 5500, "the player service waits for the library");
    check_eq(cinder_harness_count("cinder_db_open"), 1, "opened once");
    const int frames = cinder_harness_count_between("cinder_render_tick", open + 500, open + 5500);
    std::printf("  .... %d frames during 5 s of the build\n", frames);
    check(frames >= 15, "frames keep coming while it builds");
    check_eq(cinder_harness_count_between("cinder_effects_set_source_direct", 0, audio), 0,
             "no sound-chain call before the player service");
    check(cinder_harness_count_between("cinder_render_tick", audio, audio + 10000) > 50, "and the app goes on");
}

// …and a store that never opens must still hand the loop back (stalled-bringup, on the thread): the
// retries do not hold it again.
static void s_async_library_never_opens(void) {
    cinder_harness_script("cinder_frames_presented", 1);
    cinder_harness_script("cinder_render_init", 0);
    cinder_harness_script("cinder_db_open", -1);
    cinder_harness_fs_mkdir("/contents");
    cinder_harness_fs_write("/contents/cinder_async_library", "");
    cinder_harness_set_budget_ms(600000);
    cinder_harness_run();

    check(cinder_harness_count_between("cinder_get_screen_off_s", 30000, 60000) >= 15,
          "housekeeping runs while it retries");
    check(cinder_harness_count_between("cinder_get_screen_off_s", 60000, 120000) >= 30,
          "and keeps running through the later retries");
    const int tries = cinder_harness_count_between("cinder_db_open", 60000, 120000);
    std::printf("  .... %d attempts in the 60-120 s window\n", tries);
    check_range(tries, 1, 8, "the retry backs off, but has not given up");
}

// ── dark + playing: the state this device spends most of its life in ─────────────────────────
// Screen off, in a pocket, music going to Bluetooth headphones, for hours. main.cpp calls the
// awake/dark frame-rate drop "the single biggest battery lever in the app" and the whole idle
// design rests on it — and until the harness existed, nothing outside a device session could show
// that the lever was actually being pulled. A regression here (anything that keeps the loop at
// 60 Hz while the panel is dark) would be the most expensive bug the app could have, and would be
// invisible: the screen is off, so nobody would see it.
static void s_dark_playing(void) {
    healthy_device();
    cinder_harness_script("cinder_get_screen_off_s", 30);   // a realistic idle timeout
    cinder_harness_script("cinder_audio_is_playing", 1);
    cinder_harness_bt_set_radio(1);
    cinder_harness_bt_add_paired("WH-1000XM4", 0x91);
    cinder_harness_set_budget_ms(180000);
    cinder_harness_run();

    // Frame-loop rate: cinder_get_usb_dac is read three times an iteration, and once more a second by
    // housekeeping (the cable check), so at 1 Hz it is read about 240 times a minute.
    int frames = cinder_harness_count_between("cinder_get_usb_dac", 120000, 180000);
    std::printf("  .... frame loop: %d reads in the last 60s (awake would be over 11000)\n", frames);
    check_range(frames, 30, 300, "the loop drops to ~1 Hz once the panel is dark");

    check_eq(cinder_harness_count_between("cinder_render_tick", 120000, 180000), 0,
             "nothing is painted while the panel is dark");
    // Housekeeping keeps its own 1 Hz regardless of the loop rate — the sleep timer, the scrobbler
    // and the USB-host debounce all ride on it, so it is the floor the dark budget may not cross.
    check_range(cinder_harness_count_between("cinder_clock_tick", 120000, 180000), 50, 75,
                "housekeeping still runs at 1 Hz with the panel dark");

    int ipc = cinder_harness_count_between("BtCommon::GetBtStatus", 120000, 180000)
            + cinder_harness_count_between("BtXmit::GetConnectInformation", 120000, 180000)
            + cinder_harness_count_between("BtXmit::GetSoundStatus", 120000, 180000)
            + cinder_harness_count_between("BtCommon::GetPairedDeviceInfo", 120000, 180000)
            + cinder_harness_count_between("cinder_audio_current_uri", 120000, 180000);
    std::printf("  .... Sony IPC: %d calls in the last 60s\n", ipc);
    check_range(ipc, 0, 12, "a steady Bluetooth session costs single-digit IPC calls a minute");
}

// ── the log is a flash write, so its VOLUME is a defect class ────────────────────────────────
// clog_ writes one line to stderr per event and fflushes it, and the launcher redirects stderr to
// /contents/cinderhome.log — a file on the same fragile vfat partition as the user's music. A line
// on a timer is therefore a flash write per tick, for as long as the player runs, and two defects
// of exactly that shape have already shipped:
//
//   * the boot-animation re-kill ran every frame when bring-up stalled — 62 lines a second;
//   * mark_healthy_maybe logged its failure on every 1 Hz retry — 21,594 of a six-hour log's
//     21,700 lines were that one sentence.
//
// Neither is visible in a unit test and both are invisible on the device until the log is opened.
// A ceiling on lines-per-hour catches the whole class, whatever causes the next one. Six virtual
// hours costs about a second here.
static void s_log_volume(void) {
    healthy_device();
    // Panel ON for the whole six hours, deliberately: it is the chattier case. The frame loop runs
    // at 60 Hz rather than 1 Hz, so anything paced by a frame COUNT rather than the wall clock shows
    // up here at sixty times the rate it would in the dark — which is exactly how the silent-input
    // heartbeat was caught writing 499 lines an hour.
    cinder_harness_script("cinder_audio_is_playing", 1);
    cinder_harness_bt_set_radio(1);
    cinder_harness_bt_add_paired("WH-1000XM4", 0x91);
    cinder_harness_set_budget_ms(6 * 3600 * 1000);
    cinder_harness_run();

    // Boot is allowed to be chatty — it is the part anyone debugging actually reads. It is the
    // STEADY STATE that must be quiet, so measure from an hour in.
    int lines = cinder_harness_count_between("log", 3600000, 21600000);
    std::printf("  .... %d log lines over five steady-state hours\n", lines);
    check_range(lines, 0, 300, "a running player writes well under a line a minute to flash");
    // If that fails, CINDER_HARNESS_TRACE=1 dumps the trace and the offending line is in it
    // verbatim — the count says there is a problem, the trace says which sentence.
}

// ── the headphones come out mid-track ────────────────────────────────────────────────────────
// The one behaviour the Bluetooth polling work was not allowed to break, and the reason
// jack_edge.h exists as a separate testable rule. The rule has its own self-test; this checks the
// app RUNS it — that the jack node is still being read on a timer, that the transition is seen,
// and that it reaches cinder_audio_pause rather than stopping at a log line.
static void s_jack_unplug(void) {
    healthy_device();
    cinder_harness_script("cinder_audio_is_playing", 1);
    cinder_harness_fs_write_at(60000, "/sys/class/switch/cxd3778gf_h2w/state", "0\n");
    cinder_harness_set_budget_ms(120000);
    cinder_harness_run();

    check(cinder_harness_count("cinder_audio_pause") >= 1, "playback was paused");
    long long at = cinder_harness_first_ms("cinder_audio_pause");
    std::printf("  .... paused at %lldms (unplugged at 60000ms)\n", at);
    check_range(at, 60000, 63000, "paused within a couple of seconds of the jack going low");
    check_eq(cinder_harness_count_between("cinder_audio_pause", 0, 59000), 0,
             "nothing paused it before the headphones came out");
}

// The balanced jack of a ZX300. Its unplug reads 3 on the switch, not 0, and before jack_edge.h knew
// that the music played on into nothing.
static void s_jack_balanced_unplug(void) {
    healthy_device();
    cinder_harness_script("cinder_audio_is_playing", 1);
    cinder_harness_script("cinder_codec_get_jack_se", 0);
    cinder_harness_script("cinder_codec_get_jack_btl", 1);   // read once at start; 3 needs no second answer
    cinder_harness_script("cinder_codec_get_hp_amp", 2);
    cinder_harness_fs_write("/sys/class/switch/cxd3778gf_h2w/state", "4\n");
    cinder_harness_fs_write_at(60000, "/sys/class/switch/cxd3778gf_h2w/state", "3\n");
    cinder_harness_set_budget_ms(120000);
    cinder_harness_run();

    check_range(cinder_harness_first_ms("cinder_audio_pause"), 60000, 63000,
                "paused within a couple of seconds of the 4.4 mm plug coming out");
}

// A 3.5 mm plug pulled while the balanced one is in reads 0 on the shared switch. Nothing stops, and the
// linear-amp option, on here, never writes the amplifier control the balanced jack is using.
static void s_jack_balanced_stays(void) {
    healthy_device();
    cinder_harness_script("cinder_audio_is_playing", 1);
    cinder_harness_script("cinder_get_adv_flags", 1 << 5);   // Linear headphone amplifier
    cinder_harness_script("cinder_codec_get_jack_se", 1);
    cinder_harness_script("cinder_codec_get_jack_btl", 1);
    cinder_harness_script("cinder_codec_get_hp_amp", 2);
    cinder_harness_fs_write("/sys/class/switch/cxd3778gf_h2w/state", "2\n");
    cinder_harness_fs_write_at(60000, "/sys/class/switch/cxd3778gf_h2w/state", "0\n");
    cinder_harness_set_budget_ms(120000);
    cinder_harness_run();

    check_eq(cinder_harness_count("cinder_audio_pause"), 0, "the balanced jack plays on");
    check_eq(cinder_harness_count("cinder_codec_set_hp_amp_linear"), 0, "its amplifier is left alone");
}

// …and with an ordinary plug the same option still selects the linear amp, as on an A50.
static void s_jack_linear_amp(void) {
    healthy_device();
    cinder_harness_script("cinder_get_adv_flags", 1 << 5);
    cinder_harness_script("cinder_codec_get_jack_se", 1);
    cinder_harness_script("cinder_codec_get_hp_amp", 1);
    cinder_harness_set_budget_ms(30000);
    cinder_harness_run();
    check(cinder_harness_count("cinder_codec_set_hp_amp_linear") >= 1, "the 3.5 mm jack gets the linear amp");
}

// ── the native DSD switch ────────────────────────────────────────────────────────────────────
// Off after on gives back what the player started with (src/dsd_native.h): native on both jacks of a
// ZX300 with Walkman One, converting on an A50. Off from the start sends nothing at all.
static void dsd_switch(int start_mode, int start_se, bool turn_on) {
    healthy_device();
    cinder_harness_state_set("sound_service_dsd_mode", start_mode);
    cinder_harness_state_set("se_jack_dsd", start_se);
    if (turn_on) {
        const long long on_then_off[] = {1, 1, 1, 0};   // one answer every 2 s, the last one kept
        cinder_harness_script_seq("cinder_get_dsd_native", on_then_off, 4);
    }
    cinder_harness_set_budget_ms(30000);
    cinder_harness_run();
}
static void s_dsd_off_zx300(void) {
    dsd_switch(1, 1, true);
    check_eq(cinder_harness_count("sound_setting:se_hp_dsd_native_enabled=1"), 1, "on reaches the 3.5 mm jack, once");
    check_eq(cinder_harness_count("sound_setting:builtin_dsd_process_mode=1"), 2, "on and off both leave the mode native");
    check_eq(cinder_harness_count("sound_setting:builtin_dsd_process_mode=2"), 0, "the 4.4 mm jack is never told to convert");
    check_eq(cinder_harness_count("sound_setting:se_hp_dsd_native_enabled=0"), 0, "and neither is the 3.5 mm jack");
}
static void s_dsd_off_a50(void) {
    dsd_switch(2, 0, true);
    check_eq(cinder_harness_count("sound_setting:builtin_dsd_process_mode=1"), 1, "on is native");
    check_eq(cinder_harness_count("sound_setting:builtin_dsd_process_mode=2"), 1, "off converts again");
    check_eq(cinder_harness_count("sound_setting:se_hp_dsd_native_enabled=0"), 1, "and takes the 3.5 mm setting back");
}
static void s_dsd_untouched(void) {
    dsd_switch(1, 1, false);
    check_eq(cinder_harness_count("sound_setting:builtin_dsd_process_mode=1") +
             cinder_harness_count("sound_setting:builtin_dsd_process_mode=2") +
             cinder_harness_count("sound_setting:se_hp_dsd_native_enabled=0"), 0, "nothing is sent");
}

// A service with one write failing. `start` is the player's own mode and 3.5 mm answer (an A50: 2, 0;
// a ZX300: 1, 1); `sw` is the switch, one answer every 2 s, the last one kept.
static void dsd_partial(int start_mode, int start_se, int fail_mode, int fail_se,
                        const long long* sw, int n) {
    healthy_device();
    cinder_harness_state_set("sound_service_dsd_mode", start_mode);
    cinder_harness_state_set("sound_service_dsd_se", start_se);
    cinder_harness_state_set("se_jack_dsd", start_se);
    cinder_harness_state_set("sss_fail_mode", fail_mode);
    cinder_harness_state_set("sss_fail_se", fail_se);
    cinder_harness_script_seq("cinder_get_dsd_native", sw, n);
    cinder_harness_set_budget_ms(30000);
    cinder_harness_run();
}
static void dsd_ends(int mode, int se, const char* what) {
    check_eq((int)cinder_harness_state_get("sound_service_dsd_mode", -1), mode, what);
    check_eq((int)cinder_harness_state_get("sound_service_dsd_se", -1), se, "...and the 3.5 mm setting");
}
static const long long DSD_ON_OFF[] = {1, 1, 1, 0};
static const long long DSD_OFF_AT_ONCE[] = {1, 0};
static const long long DSD_TOGGLES[] = {1, 0, 1, 0, 1, 0};
// Each A50 case has one write fail once (or for good), then the switch goes off.
static void s_dsd_se_fails(void) {
    dsd_partial(2, 0, 0, 1, DSD_ON_OFF, 4);
    dsd_ends(2, 0, "3.5 mm write failed once: off still gives the A50's converting mode back");
}
static void s_dsd_mode_fails(void) {
    dsd_partial(2, 0, 1, 0, DSD_ON_OFF, 4);
    dsd_ends(2, 0, "mode write failed once: off converts");
}
static void s_dsd_off_in_retry(void) {
    dsd_partial(2, 0, 0, 1, DSD_OFF_AT_ONCE, 2);
    dsd_ends(2, 0, "off right after a half-done on puts the mode back");
    dsd_partial(2, 0, 1, 0, DSD_OFF_AT_ONCE, 2);
    dsd_ends(2, 0, "...and after the other half");
}
// On, then off with the 3.5 mm write failing, then on again before the retry: on has to go again.
static void s_dsd_off_half(void) {
    static const long long sw[] = {1, 0, 1};
    dsd_partial(2, 0, 0, 2, sw, 3);
    dsd_ends(1, 1, "on, half an off, on ends native");
}
static void s_dsd_both_fail(void) {
    dsd_partial(2, 0, -1, -1, DSD_ON_OFF, 4);
    dsd_ends(2, 0, "nothing lands, nothing changes");
    check_eq(cinder_harness_count("sound_setting:builtin_dsd_process_mode=2"), 0, "and off sends nothing");
}
static void s_dsd_toggles(void) {
    dsd_partial(2, 0, 0, 0, DSD_TOGGLES, 6);
    dsd_ends(2, 0, "A50 after three rounds");
    dsd_partial(1, 1, 0, 0, DSD_TOGGLES, 6);
    dsd_ends(1, 1, "ZX300 after three rounds");
}
static void s_dsd_zx300_fails(void) {
    dsd_partial(1, 1, 0, 1, DSD_ON_OFF, 4);
    dsd_ends(1, 1, "ZX300, 3.5 mm write failed once");
    dsd_partial(1, 1, 1, 0, DSD_OFF_AT_ONCE, 2);
    dsd_ends(1, 1, "ZX300, off right after the mode write failed");
}

// ── a PC is plugged in ───────────────────────────────────────────────────────────────────────
// The USB-MSC handoff is the one path whose own header warns that getting the ordering wrong "eats
// the user's library". This does not check the ordering — that is shell, and the launcher's own
// 44-case matrix covers it — but it does check the trigger: that the app notices a data host, that
// it debounces rather than firing on the first sample, and that it goes exactly once.
// About's row reaches the shell, and its thread answers. No /contents folder can be made here (only
// fopen is faked), so the answer is "cannot write"; the folder itself is report_selftest's.
static void s_bug_report(void) {
    healthy_device();
    cinder_harness_input_enable();
    cinder_harness_script("cinder_tap", 77 /* CINDER_ACT_BUG_REPORT */);
    cinder_harness_tap_at(22000, 240, 400);
    cinder_harness_set_budget_ms(30000);
    cinder_harness_run();
    check_eq(cinder_harness_count("cinder_report_done"), 2, "saving, then how it went");
}

static void s_usb_msc(void) {
    healthy_device();
    cinder_harness_fs_write_at(60000, "/sys/class/power_supply/usb/online", "1\n");
    cinder_harness_fs_write_at(60000, "/sys/class/power_supply/usb/present", "1\n");
    cinder_harness_fs_write_at(60000, "/sys/class/android_usb/android0/state", "CONFIGURED\n");
    cinder_harness_set_budget_ms(120000);
    cinder_harness_run();

    long long at = cinder_harness_first_ms("cinder_show_usb_storage");
    std::printf("  .... MSC modal raised at %lldms (host appeared at 60000ms)\n", at);
    check(at >= 60000, "did not hand the volume over before a host was there");
    check_range(at, 60000, 65000, "noticed the host within a few seconds");
    check_eq(cinder_harness_count("cinder_show_usb_storage"), 1, "handed over exactly once");
    // The app releases PlayerService's grip on /contents before the unmount — a paused service
    // keeps the current track's file open, and that alone makes the unmount fail EBUSY and the PC
    // see a reader with no medium.
    check(cinder_harness_count("cinder_audio_release_sequence") >= 1,
          "released the pinned track sequence before handing the volume over");
    // A scan still running when the volumes go sees no files and deletes the whole library (11-10).
    check(cinder_harness_count("pst:MediaScanner::Cancel") >= 1,
          "cancelled any library scan before handing the volume over");
}

// ── auto power-off, and the guards that keep it out of somebody's hand ───────────────────────
// Sony has this and Cinder did not, so a paused device with the screen dark ran until the battery
// was flat — the largest item in the 2026-08-16 battery audit. It is off by default and has four
// guards, each of which is a way it could otherwise switch the device off while someone is using
// it. Three scenarios: it fires when it should, and it does not fire in the two cases where firing
// would be the bug.
//
// The idle one also pins the FIFTH guard, added after the harness found it missing: power_action
// only returns when the helper failed, and this block runs at ~1 Hz, so a device whose setuid bit
// is gone forked the helper and wrote three log lines every second for ever — 3,541 attempts and
// 10,623 flushed lines in one virtual hour. (The harness's `system` is a recording stub, so here
// the helper always "fails", which is precisely the case worth testing.)
static void s_auto_off_idle(void) {
    healthy_device();
    cinder_harness_script("cinder_get_auto_off_min", 1);
    cinder_harness_script("cinder_get_screen_off_s", 30);
    cinder_harness_set_budget_ms(3600000);
    cinder_harness_run();

    const char* helper = "system:/system/vendor/cinder/bin/cinder-power off";
    long long at = cinder_harness_first_ms(helper);
    std::printf("  .... first power-off attempt at %lldms (1 min idle)\n", at);
    check_range(at, 60000, 66000, "powered off a minute after the last input");

    int tries = cinder_harness_count(helper);
    // From the first attempt on: start-up's own lines are not this scenario's business.
    int lines = cinder_harness_count_between("log", at, 3600000);
    std::printf("  .... %d attempts over the hour, %d log lines\n", tries, lines);
    check_range(tries, 1, 20, "a helper that cannot work is retried slowly, not once a second");
    check_range(lines, 1, 60, "and does not narrate every attempt");
    // On every Linux, and never the player's.
    FILE* real = std::fopen("/sys/kernel/uevent_seqnum", "r");
    check(real == nullptr, "this machine's own /sys is hidden from the app");
    if (real) std::fclose(real);
}

static void s_auto_off_playing(void) {
    healthy_device();
    cinder_harness_script("cinder_get_auto_off_min", 1);
    cinder_harness_script("cinder_get_screen_off_s", 30);
    cinder_harness_script("cinder_audio_is_playing", 1);
    cinder_harness_set_budget_ms(300000);
    cinder_harness_run();
    check_eq(cinder_harness_count("system:/system/vendor/cinder/bin/cinder-power off"), 0,
             "never powers off while the service says audio is playing");
}

static void s_auto_off_charging(void) {
    healthy_device();
    cinder_harness_script("cinder_get_auto_off_min", 1);
    cinder_harness_script("cinder_get_screen_off_s", 30);
    cinder_harness_fs_write("/sys/class/power_supply/battery/status", "Charging\n");
    cinder_harness_fs_write("/sys/class/power_supply/usb/online", "1\n");
    cinder_harness_set_budget_ms(300000);
    cinder_harness_run();
    check_eq(cinder_harness_count("system:/system/vendor/cinder/bin/cinder-power off"), 0,
             "never powers off a device sitting on a charger");
}

// ── low battery: warn, then power off before the cell browns out ─────────────────────────────
// Sony's critical-battery shutdown lives in the stock Qt app (model/force_shutdown/ForceShutdown.cpp)
// — the app Cinder replaces — so battery_guard is the ONLY thing on this device that turns it off on
// a flat battery. It shipped deciding "on battery" from status == "Discharging", and this board's
// battery driver reports "Not charging" with no charger attached: the guard returned on its first
// line for every discharge, and the player ran to the hardware cutoff with no warning and no clean
// shutdown. The rule is now the charger-detect nodes, and these pin both directions of it.
static const char* kPowerOff = "system:/system/vendor/cinder/bin/cinder-power off";

static void low_battery(const char* pct, const char* status, const char* usb_online) {
    healthy_device();
    cinder_harness_fs_write("/sys/class/power_supply/battery/capacity", pct);
    cinder_harness_fs_write("/sys/class/power_supply/battery/status", status);
    cinder_harness_fs_write("/sys/class/power_supply/usb/online", usb_online);
    cinder_harness_set_budget_ms(60000);
    cinder_harness_run();
}

static void s_low_battery_not_charging(void) {
    low_battery("3\n", "Not charging\n", "0\n");   // what the device reports on battery alone
    long long at = cinder_harness_first_ms(kPowerOff);
    std::printf("  .... first power-off attempt at %lldms\n", at);
    check_range(at, 0, 25000, "a critical battery with no charger attached powers off");
    check_eq(cinder_harness_count(kPowerOff), 1, "once — the retry back-off holds for a minute's run");
}

static void s_low_battery_discharging(void) {
    low_battery("3\n", "Discharging\n", "0\n");    // the kernel's other name for the same state
    check_range(cinder_harness_first_ms(kPowerOff), 0, 25000,
                "\"Discharging\" with no charger attached powers off too");
}

static void s_low_battery_on_charger(void) {
    low_battery("3\n", "Not charging\n", "1\n");   // cable in, charge held: plugged in, not dying
    check_eq(cinder_harness_count(kPowerOff), 0,
             "never powers off at 3% while a charger is attached, whatever the status string says");
}

// ── one scrobbler per play ───────────────────────────────────────────────────────────────────
// unknown321/scrobbler appends to the same .scrobbler.log, so with both alive every play reached
// Last.fm twice. Cinder stands its own down when that process is running — and only then.
static void s_scrobble_opens(void) {
    healthy_device();
    cinder_harness_set_budget_ms(20000);
    cinder_harness_run();
    check_eq(cinder_harness_count("cinder_scrobble_open"), 1, "scrobbles when it is the only scrobbler");
}

static void s_scrobble_yields(void) {
    healthy_device();
    cinder_harness_fs_write("/proc/321/cmdline", "/system/vendor/unknown321/bin/scrobbler");
    cinder_harness_set_budget_ms(20000);
    cinder_harness_run();
    check_eq(cinder_harness_count("cinder_scrobble_open"), 0,
             "stands down while unknown321/scrobbler is running");
}

// ── opt-in components ────────────────────────────────────────────────────────────────────────
// Library search installs no binary, only a flag. The shell must turn the button on exactly when
// the installer left that flag — the default install says no.
static void s_search_off_by_default(void) {
    healthy_device();
    cinder_harness_set_budget_ms(20000);
    cinder_harness_run();
    check_eq(cinder_harness_count("cinder_set_search_enabled"), 0, "no flag, no search button");
}

static void s_search_on_with_flag(void) {
    healthy_device();
    cinder_harness_fs_write("/data/cinder/search_on", "1\n");
    cinder_harness_set_budget_ms(20000);
    cinder_harness_run();
    check_eq(cinder_harness_count("cinder_set_search_enabled"), 1,
             "the installer's flag turns search on, once");
}

static void s_low_battery_warns(void) {
    low_battery("8\n", "Not charging\n", "0\n");
    check(cinder_harness_count("cinder_toast") >= 1, "warns below 10% on battery");
    check_eq(cinder_harness_count(kPowerOff), 0, "…and does not power off above the critical level");
}

// ── soundscapes ─────────────────────────────────────────────────────────────────────────────
// The shell tells libcinder_mono.so what to play through /tmp/cinder_ambient, at the "on its own"
// level while nothing plays and the "with music" level while music does, and tells the page where
// the sound is going. There is no libasound here, so the shell's own player cannot open the jack:
// the honest answer on the page is then "no output", never a claim that it is playing.
static std::string ambient_line() {
    char b[64] = { 0 };
    if (cinder_harness_fs_read("/tmp/cinder_ambient", b, sizeof b) < 0) return "<none>";
    return b;
}
static long long last_route() {
    const int n = cinder_harness_count("cinder_set_ambient_route");
    return n ? cinder_harness_arg("cinder_set_ambient_route", n - 1) : -1;
}

static void s_ambient_alone(void) {
    healthy_device();
    cinder_harness_fs_mkdir("/tmp");
    cinder_harness_state_set("ambient_sound", 4);
    cinder_harness_state_set("ambient_alone", 600);
    cinder_harness_state_set("ambient_music", 150);
    cinder_harness_set_budget_ms(15000);
    cinder_harness_run();
    check(ambient_line() == "4 600\n", "nothing playing: the line carries the on-its-own level");
    check_eq(last_route(), 7, "…and with no way to open the jack the page says so (no output)");
    check(cinder_harness_count("cinder_get_ambient") < 40, "read about once a second, not per frame");
    check(cinder_harness_count("dlopen:libasound.so.2") <= 1, "libasound is looked for once, not every second");
}

static void s_ambient_over_music(void) {
    healthy_device();
    cinder_harness_fs_mkdir("/tmp");
    cinder_harness_script("cinder_audio_is_playing", 1);
    cinder_harness_state_set("ambient_sound", 6);
    cinder_harness_state_set("ambient_alone", 600);
    cinder_harness_state_set("ambient_music", 150);
    cinder_harness_set_budget_ms(15000);
    cinder_harness_run();
    check(ambient_line() == "6 150\n", "music playing: the line carries the with-music level");
    check_eq(last_route(), 5, "…and without the sound-service hook the page says it is silent over music");
}

static void s_ambient_off(void) {
    healthy_device();
    cinder_harness_fs_mkdir("/tmp");
    cinder_harness_state_set("ambient_sound", 4);
    cinder_harness_state_set("ambient_alone", 600);
    cinder_harness_state_set_at(6000, "ambient_sound", 0);
    cinder_harness_set_budget_ms(15000);
    cinder_harness_run();
    check(ambient_line() == "0 0\n", "switched off mid-run: the line goes to off");
    check_eq(last_route(), 0, "…and so does the page");
}

// ── a sagging gauge must not switch the player off ───────────────────────────────────────────
// This board has no fuel gauge: `capacity` is derived from terminal voltage (r = 0.96 against
// `voltage_now` over the 123-sample log in artifacts/session), so it falls tens of points the moment
// the amp, the screen and the radio draw current, and comes back when they stop. Reported by the
// owner 2026-09-18: 22%, then 58% seconds later, then 61%. The level the app reports is slew-limited
// to one point per poll for exactly this reason — and `battery_guard` reads that level, so a dip
// cannot reach the power-off path on its own.
static void s_battery_dip_does_not_power_off(void) {
    healthy_device();
    cinder_harness_fs_write("/sys/class/power_supply/battery/capacity", "40\n");
    cinder_harness_fs_write("/sys/class/power_supply/battery/status", "Not charging\n");
    cinder_harness_fs_write("/sys/class/power_supply/usb/online", "0\n");
    // A sag deep enough to be "critical", held for three polls, then gone — which is what a loud
    // passage on a nearly-empty-looking gauge looks like from sysfs.
    cinder_harness_fs_write_at(15000, "/sys/class/power_supply/battery/capacity", "2\n");
    cinder_harness_fs_write_at(45000, "/sys/class/power_supply/battery/capacity", "40\n");
    cinder_harness_set_budget_ms(90000);
    cinder_harness_run();
    check_eq(cinder_harness_count(kPowerOff), 0,
             "a transient dip to 2% never reaches the power-off path");
    // …and the number on screen barely moves: one point per poll, not 38 in one step.
    const int n = cinder_harness_count("cinder_set_battery");
    check(n > 0, "the gauge still runs");
    long long lowest = 100;
    for (int i = 0; i < n; i++) {
        const long long v = cinder_harness_arg("cinder_set_battery", i);
        if (v < lowest) lowest = v;
    }
    std::printf("  .... lowest level reported during the dip: %lld%%\n", lowest);
    check_range(lowest, 33, 40, "the reported level slews instead of following the sag");
}

// THE CASE THE OWNER ACTUALLY REPORTED: 22%, then 58% seconds after the cable went in. Plugging a
// charger in raises terminal voltage immediately — the charger's regulation voltage less the drop
// across the cell's own resistance — so a voltage-derived gauge reads a fuller battery before any
// charge has gone in. The level must walk there, not jump.
static void s_battery_jump_on_charger_is_slewed(void) {
    healthy_device();
    cinder_harness_fs_write("/sys/class/power_supply/battery/capacity", "22\n");
    cinder_harness_fs_write("/sys/class/power_supply/battery/status", "Not charging\n");
    cinder_harness_fs_write("/sys/class/power_supply/usb/online", "0\n");
    // The cable lands at 20 s and the reading jumps 36 points with it.
    cinder_harness_fs_write_at(20000, "/sys/class/power_supply/usb/online", "1\n");
    cinder_harness_fs_write_at(20000, "/sys/class/power_supply/battery/status", "Charging\n");
    cinder_harness_fs_write_at(20000, "/sys/class/power_supply/battery/capacity", "58\n");
    cinder_harness_set_budget_ms(60000);
    cinder_harness_run();
    const int n = cinder_harness_count("cinder_set_battery");
    check(n > 2, "the gauge ran");
    long long biggest = 0;
    for (int i = 1; i < n; i++) {
        const long long a = cinder_harness_arg("cinder_set_battery", i - 1);
        const long long b = cinder_harness_arg("cinder_set_battery", i);
        const long long step = b > a ? b - a : a - b;
        if (step > biggest) biggest = step;
    }
    std::printf("  .... biggest single step: %lld points\n", biggest);
    check_eq(biggest, 1, "no step is bigger than one point, however far the reading jumps");
    // And it is walking the right way: the last reading is above where it started.
    check(cinder_harness_arg("cinder_set_battery", n - 1) > 22,
          "the level climbs toward the new reading instead of ignoring it");
}

// …and the protection still works: a battery that is really flat reads low every time it is asked,
// so the slew limit converges on it and the player goes down cleanly. (The three scenarios above
// pin the immediate case, where the first reading of the session IS the flat one and seeds the
// level directly; this one pins the arriving-there case.)
static void s_battery_really_flat_still_powers_off(void) {
    healthy_device();
    cinder_harness_fs_write("/sys/class/power_supply/battery/capacity", "6\n");
    cinder_harness_fs_write("/sys/class/power_supply/battery/status", "Not charging\n");
    cinder_harness_fs_write("/sys/class/power_supply/usb/online", "0\n");
    cinder_harness_fs_write_at(15000, "/sys/class/power_supply/battery/capacity", "1\n");
    cinder_harness_set_budget_ms(90000);
    cinder_harness_run();
    const long long at = cinder_harness_first_ms(kPowerOff);
    std::printf("  .... power-off at %lldms\n", at);
    check_range(at, 15000, 80000, "a sustained flat battery still powers off, within a minute");
}

// BOOT TO STOCK HANDS SONY'S EQ BACK. Cinder selects the 10-band EQ with SetSelectUsingEq and the
// sound service keeps that across a restart; the stock player draws the six-band and never calls
// the selector, so its equalizer came up stored and out of the path (r/walkman, 2026-10-04: "no
// difference in sound, whatever I do with the EQ"). The last selector Cinder sends before the
// restart has to be 1 = Eq6band, with Source Direct off, and it has to go BEFORE the helper runs.
static void s_boot_to_stock_hands_the_eq_back(void) {
    healthy_device();
    cinder_harness_input_enable();
    cinder_harness_script("cinder_tap", 22 /* CINDER_ACT_BOOT_TO_STOCK */);
    cinder_harness_tap_at(18000, 240, 400);
    cinder_harness_set_budget_ms(25000);
    cinder_harness_run();

    const char* restart = "system:/system/vendor/cinder/bin/cinder-power restart";
    check(cinder_harness_count(restart) >= 1, "the restart helper ran");
    int n = cinder_harness_count("cinder_effects_set_tone_system");
    check(n >= 2, "the selector is sent at boot and again on the way out");
    check_eq(cinder_harness_arg("cinder_effects_set_tone_system", n - 1), 1,
             "the last selector sent is the six-band, the one stock draws");
    int d = cinder_harness_count("cinder_effects_set_source_direct");
    check(d >= 1, "Source Direct is sent on the way out");
    check_eq(cinder_harness_arg("cinder_effects_set_source_direct", d - 1), 0, "…and it is off");
    check(cinder_harness_last_ms("cinder_effects_set_tone_system") <= cinder_harness_first_ms(restart),
          "the hand-back lands before the restart");
}

// …AND THE SCREEN'S BRIGHTNESS. The display service keeps its level over a restart, and Night's is 1:
// stock then came up on a panel too dark to read (#83).
static void s_boot_to_stock_lights_the_panel(void) {
    healthy_device();
    backlight_node_reachable();
    cinder_harness_display_backlight_start(1);   // left by a restart in Night: not the level to go back to
    cinder_harness_script("cinder_get_night", 1);
    cinder_harness_input_enable();
    cinder_harness_script("cinder_tap", 22 /* CINDER_ACT_BOOT_TO_STOCK */);
    cinder_harness_tap_at(18000, 240, 400);
    cinder_harness_set_budget_ms(25000);
    cinder_harness_run();

    const char* bl = "display:SetLCDBacklightBrightness";
    const char* restart = "system:/system/vendor/cinder/bin/cinder-power restart";
    check(cinder_harness_count_between(bl, 0, 18000) >= 1, "Night dimmed the panel");
    check(cinder_harness_count(restart) >= 1, "the restart helper ran");
    check_eq(cinder_harness_display_backlight(), 2, "stock starts at the day level");
    check(cinder_harness_last_ms(bl) <= cinder_harness_first_ms(restart), "…set before the restart");
}

// ── the DSP reconcile must not depend on having found a settings file ────────────────────────
// The DSP is not ours and does not boot empty: it holds whatever the stock player last left in it.
// This used to run only `if (g_settings_loaded)`, so on a boot with no readable
// /contents/cinder_settings.conf — vfat, handed wholesale to a PC for USB-MSC, "both corruptible
// and periodically absent" by this file's own description — Cinder drew its own defaults, sent
// nothing, and the screen said one thing while the hardware did another for the whole session.
//
// Two of the calls are not user preferences at all, which is what made the gate indefensible:
// SetSelectUsingEq (the device sits on the six-band EQ, which Cinder does not expose, so without
// it every band the EQ screen writes is stored and never put in the path) and the BT sound-effect
// flag. Both are assertions about somebody else's state.
static void s_dsp_reconcile_no_settings(void) {
    healthy_device();
    cinder_harness_script("cinder_settings_load", 0);   // no saved settings, the awkward case
    cinder_harness_set_budget_ms(20000);
    cinder_harness_run();

    // The selector reaches SetSelectUsingEq through cinder_effects_set_tone_system, not through
    // the identically-named cinder_effects_set_select_using_eq — two FFI entry points, one Sony
    // method (effect_shim.cpp). The harness sees the FFI boundary, so a scenario has to name the
    // call the app actually makes; asserting on the other one fails against perfectly good code.
    check(cinder_harness_count("cinder_effects_set_tone_system") >= 1,
          "the EQ/tone selector is pushed even with no settings file");
    check(cinder_harness_count("cinder_effects_set_eq") >= 1, "the EQ is pushed at boot");
    check(cinder_harness_count("cinder_effects_set_dsee_hx") >= 1, "the sound chain is pushed at boot");
    check(cinder_harness_count("cinder_effects_set_vpt") >= 1, "…including VPT");
    // The one that genuinely IS a restore stays gated: with no file there is nothing to restore.
    check_eq(cinder_harness_count("cinder_audio_set_repeat_one"), 0,
             "repeat-one is not 'restored' from a file that does not exist");
}

// ── Direct on a player whose sound service has no Source Direct (owner's log, 2026-11-09) ──────
// Stock's DmpFeature says no Source Direct, and the service keeps SetSourceDirect(1) at 0: the
// owner's Sound page said DIRECT MODE: BYPASSED all day while VPT, Clear Bass and the EQ played. So
// there Direct is made by switching everything off. Two scenarios: stock, and a player with the
// feature (direct-sony), where Sony's own bypass is used and the effects are left as the user set them.
// ── Vinyl character (owner, 2026-12-31: "never heard any difference") ──────────────────────────
// Sony's type number is a row of vinylcoeff.csv and row 0 has every block off, so the list position
// must never be sent. Rows 9 to 12 are what Sony's own player sends.
static void vinyl_run(int character, int row) {
    healthy_device();
    cinder_harness_script("cinder_get_sound_flags", 2);   // Vinyl on
    cinder_harness_script("cinder_get_vinyl_type", character);
    cinder_harness_set_budget_ms(20000);
    cinder_harness_run();
    const int n = cinder_harness_count("cinder_effects_set_vinylizer_type");
    check(n >= 1, "the Vinyl character is sent");
    check_eq(n ? cinder_harness_arg("cinder_effects_set_vinylizer_type", n - 1) : -1, row,
             "…as Sony's preset row, not the list position");
}
static void s_vinyl_standard(void)  { vinyl_run(0, 9); }
static void s_vinyl_turntable(void) { vinyl_run(1, 11); }
static void s_vinyl_arm(void)       { vinyl_run(2, 10); }
static void s_vinyl_noise(void)     { vinyl_run(3, 12); }

static void direct_run(bool stock) {
    healthy_device();
    if (stock) cinder_harness_state_set("stock_dmp_feature", 1);
    cinder_harness_script("cinder_get_adv_flags", 1);    // Direct
    cinder_harness_script("cinder_get_sound_flags", 4);  // VPT on underneath
    cinder_harness_script("cinder_get_clear_bass", 1);
    cinder_harness_set_budget_ms(20000);
    cinder_harness_run();
}
static long long last_arg(const char* name) {
    const int n = cinder_harness_count(name);
    return n ? cinder_harness_arg(name, n - 1) : -1;
}
static void s_direct_without_source_direct(void) {
    direct_run(true);
    check_eq(last_arg("cinder_effects_set_vpt"), 0, "VPT is switched off under Direct");
    check_eq(last_arg("cinder_effects_set_source_direct"), 0, "the bypass it lacks is not asked for");
    check_eq(last_arg("cinder_effects_set_tone_system"), 2, "Clear Bass gives the selector to the ten-band");
    check_eq(cinder_harness_count("cinder_effects_set_eq6"), 0, "Clear Bass is never raised");
}
static void s_direct_with_source_direct(void) {
    direct_run(false);
    check_eq(last_arg("cinder_effects_set_source_direct"), 1, "Sony's own bypass is used");
    check_eq(last_arg("cinder_effects_set_vpt"), 1, "VPT keeps the user's setting under it");
}

// ── the whole mass-storage round trip: cable in, cable out ───────────────────────────────────
// The exit path is not a second feature, it is the SAME one — the modal, the remount and the USB
// mode all have to come back, and the only way out of the modal is Back. `cinder_input` is only
// reached from the MSC branch in this harness (input_pump never fires without /dev/input), so
// scripting it to answer Back is how the cable-pull exit gets exercised.
//
// The other half of this scenario is what the app does while the session is WEDGED. `cinder-msc` is
// a recording stub here, so the gadget LUN never gets a backing file — the "PC sees a reader with
// no medium" case the code's own comments are about. `ensure_msc_lun` runs a retry ladder costing
// about two seconds of sleeps, and it is called from the ~1 Hz housekeeping, so before this was
// found the render thread spent two seconds out of every one inside it: an entire MSC session with
// a UI that does not repaint and a Back button sampled every other second.
static void s_msc_cycle(void) {
    healthy_device();
    cinder_harness_script("cinder_input", 19 /* CINDER_ACT_EXIT_USB_MSC */);
    cinder_harness_fs_write_at(60000,  "/sys/class/power_supply/usb/online", "1\n");
    cinder_harness_fs_write_at(60000,  "/sys/class/power_supply/usb/present", "1\n");
    cinder_harness_fs_write_at(60000,  "/sys/class/android_usb/android0/state", "CONFIGURED\n");
    cinder_harness_fs_write_at(120000, "/sys/class/power_supply/usb/online", "0\n");
    cinder_harness_fs_write_at(120000, "/sys/class/power_supply/usb/present", "0\n");
    cinder_harness_fs_write_at(120000, "/sys/class/android_usb/android0/state", "DISCONNECTED\n");
    cinder_harness_set_budget_ms(200000);
    cinder_harness_run();

    check_eq(cinder_harness_count("system:/system/vendor/cinder/bin/cinder-msc on"), 1,
             "handed the volume over once when the cable went in");
    long long off = cinder_harness_first_ms("system:/system/vendor/cinder/bin/cinder-msc off");
    std::printf("  .... released at %lldms (cable pulled at 120000ms)\n", off);
    check_range(off, 120000, 126000, "took it back when the cable came out");
    // ClosePlayer on the way in costs the service its sequence. The next play press must find one
    // to hand back, or it does nothing until a song is tapped (device, 2026-09-28).
    const int rearm = cinder_harness_count("cinder_resume_rearm");
    check_eq(rearm, 1, "the Up Next list is re-armed for the next play press after the session");
    check_eq(cinder_harness_count("cinder_settings_reread"), 1,
             "settings changed on the computer are taken once, after the session");

    // The wedged-session guard. The ladder writes the LUN backing file eight times per run, so the
    // count of those writes is the count of ladders — one a second would be ~60 over the session.
    int lun_writes = cinder_harness_count(
        "system:echo /emmc@contents > /sys/class/android_usb/android0/f_mass_storage/lun/file 2>/dev/null");
    std::printf("  .... %d LUN bind attempts over a 60s wedged session\n", lun_writes);
    check_range(lun_writes, 1, 80, "a LUN that will not bind is retried on a timer, not continuously");
}

// The time the computer had the player is not idle time. The idle clock kept running through the
// session, so the panel went dark within a second of the cable coming out (#83).
static void s_msc_screen_stays_on(void) {
    healthy_device();
    cinder_harness_script("cinder_get_screen_off_s", 30);
    cinder_harness_script("cinder_input", 19 /* CINDER_ACT_EXIT_USB_MSC */);
    plug_into_pc_at(20000);
    cinder_harness_fs_write_at(120000, "/sys/class/power_supply/usb/online", "0\n");
    cinder_harness_fs_write_at(120000, "/sys/class/power_supply/usb/present", "0\n");
    cinder_harness_fs_write_at(120000, "/sys/class/android_usb/android0/state", "DISCONNECTED\n");
    cinder_harness_set_budget_ms(180000);
    cinder_harness_run();

    const long long off = cinder_harness_first_ms("system:/system/vendor/cinder/bin/cinder-msc off");
    const long long dark = cinder_harness_last_ms("display:SetLCDBacklightBrightness");
    std::printf("  .... released at %lldms, screen off at %lldms\n", off, dark);
    check_range(off, 120000, 126000, "took the volume back when the cable came out");
    check_eq(cinder_harness_display_backlight(), 0, "ending dark, after the idle blank");
    check_range(dark - off, 25000, 40000, "the screen goes dark a full timeout later, not at once");
}

// Something holds /contents (an FM recording), so the hand-over is refused. The cable stays in:
// one try, the player comes back as it does after a session, and the music is left alone after that.
static void s_msc_busy(void) {
    healthy_device();
    cinder_harness_script("cinder_input", 19 /* CINDER_ACT_EXIT_USB_MSC */);
    cinder_harness_script("cinder-msc on", 1);
    plug_into_pc_at(60000);
    cinder_harness_set_budget_ms(120000);
    cinder_harness_run();

    check_eq(cinder_harness_count("system:/system/vendor/cinder/bin/cinder-msc on"), 1,
             "one refused hand-over per plug-in, not one a second");
    check_eq(cinder_harness_count("cinder_resume_rearm"), 1,
             "▶ has a player and a queue again after the refusal");
    check_eq(cinder_harness_count("cinder_toast_key"), 1, "a refused hand-over says why");
}

// The index scan holds /contents: the automatic hand-over waits for it instead of being refused.
static void s_msc_scan(void) {
    healthy_device();
    cinder_harness_script("cinder_index_busy", 1);
    plug_into_pc_at(60000);
    cinder_harness_set_budget_ms(90000);
    cinder_harness_run();

    check_eq(cinder_harness_count("system:/system/vendor/cinder/bin/cinder-msc on"), 0,
             "no hand-over while the index is being read");
}

// The same trip with an update package copied during it: Sony's updater is about to restart the
// player, so no automatic scan is asked for. A package that was already there changes nothing.
static void msc_trip(bool copied) {
    healthy_device();
    cinder_harness_script("cinder_input", 19 /* CINDER_ACT_EXIT_USB_MSC */);
    cinder_harness_fs_write("/contents/NW_WM_FW.UPG", "an old package");
    cinder_harness_fs_write_at(60000,  "/sys/class/power_supply/usb/online", "1\n");
    cinder_harness_fs_write_at(60000,  "/sys/class/power_supply/usb/present", "1\n");
    cinder_harness_fs_write_at(60000,  "/sys/class/android_usb/android0/state", "CONFIGURED\n");
    if (copied) cinder_harness_fs_write_at(90000, "/contents/NW_WM_FW.UPG", "a new, longer package");
    cinder_harness_fs_write_at(120000, "/sys/class/power_supply/usb/online", "0\n");
    cinder_harness_fs_write_at(120000, "/sys/class/power_supply/usb/present", "0\n");
    cinder_harness_fs_write_at(120000, "/sys/class/android_usb/android0/state", "DISCONNECTED\n");
    cinder_harness_set_budget_ms(200000);
    cinder_harness_run();
    const int scans = cinder_harness_count_between("pst:MediaScanner::Scan", 115000, 200000);
    std::printf("  .... %d scan requests after the session\n", scans);
    if (copied) check_eq(scans, 0, "no scan just before the update restarts the player");
    else        check_range(scans, 1, 20, "new music is scanned for after an ordinary session");
}
// #83: with a card in, the app's own thread asks every volume for its space but the card's, whose
// answer can take longer than the watchdog allows while Sony's scanner reads it.
static void s_card_space(void) {
    healthy_device();
    cinder_harness_fs_write("/dev/block/mmcblk1", "");
    cinder_harness_fs_write("/proc/mounts",
        (std::string(kMountsWithContents) +
         "/dev/block/mmcblk1p1 /contents_ext fuse.exfatfuse rw 0 0\n").c_str());
    cinder_harness_script("cinder_card_space", 1);   // an answer that came after the first report
    cinder_harness_set_budget_ms(60000);
    cinder_harness_run();

    check(cinder_harness_count("statvfs:/contents") > 0, "the player's own space is read");
    check_eq(cinder_harness_count("statvfs:/contents_ext"), 0, "the card is never asked here");
    check(cinder_harness_count("cinder_card_space") > 5, "its last answer is watched");
}
static void s_msc_update(void) { msc_trip(true); }
static void s_msc_music(void)  { msc_trip(false); }

// ── touch and buttons: the half of the app that had no off-device exercise at all ────────────
// cinder-home reads /dev/input directly, so until the harness grew fake nodes, every gesture and
// every button — the whole path from a raw evdev code to carry_out — was covered by nothing.
// (cinder-ui's 404 tests cover the NAVIGATOR's decisions; these cover getting there.)
//
// The navigator itself is a stub here, so `cinder_input` returns "no action" and nothing downstream
// of it runs. What these check is everything on THIS side of that boundary: that raw codes decode
// to the right logical button, that a contact becomes a tap and a drag becomes a drag, and the
// screen-wake rules main.cpp owns outright.

// The panel is dark and you touch it. The touch must WAKE it and must NOT also press whatever was
// under your finger — you were reaching for a dark screen, not for a control. A wake that fails is
// indistinguishable from a dead device, which is why this one is worth pinning.
static void s_wake_on_touch(void) {
    healthy_device();
    cinder_harness_input_enable();
    cinder_harness_script("cinder_get_screen_off_s", 30);
    cinder_harness_tap_at(60000, 240, 400);   // the first touch after it goes dark
    cinder_harness_tap_at(65000, 240, 400);   // and one while it is awake
    cinder_harness_set_budget_ms(80000);
    cinder_harness_run();

    check_eq(cinder_harness_count_between("cinder_tap", 0, 62000), 0,
             "the tap that woke the panel was not also delivered to the UI");
    check(cinder_harness_count_between("cinder_tap", 62000, 80000) >= 1,
          "the next tap, on a lit panel, was");
    long long woke = cinder_harness_first_ms("cinder_touch_down");
    std::printf("  .... first delivered contact at %lldms (dark tap was at 60000ms)\n", woke);
    check(woke > 62000, "…and it is the second one");
}

// Dark by POWER: a touch does nothing at all, and Power lights the panel. The first tap after that
// is a real one. It used to be swallowed as the end of the touch in the dark.
static void s_tap_after_dark_touch(void) {
    healthy_device();
    cinder_harness_input_enable();
    cinder_harness_script("cinder_input", 10 /* SLEEP */);   // the stub UI's answer to Power
    cinder_harness_key_at(10000, 116, 1); cinder_harness_key_at(10080, 116, 0);
    cinder_harness_tap_at(12000, 240, 400);     // in the dark
    cinder_harness_key_at(15000, 116, 1); cinder_harness_key_at(15080, 116, 0);
    cinder_harness_tap_at(18000, 240, 400);
    cinder_harness_set_budget_ms(25000);
    cinder_harness_run();

    check_eq(cinder_harness_count_between("cinder_tap", 0, 16000), 0,
             "a touch on a panel Power turned off does nothing");
    check_eq(cinder_harness_count_between("cinder_tap", 17000, 25000), 1,
             "the first tap after Power lights it again acts");
}

// A contact becomes a tap; a vertical drag becomes a drag and a fling, not a tap. The distinction
// is 26 px of travel, and getting it wrong means either a list you cannot scroll or a row that
// fires every time you try to.
static void s_touch_gestures(void) {
    healthy_device();
    cinder_harness_input_enable();
    cinder_harness_tap_at(30000, 240, 400);
    cinder_harness_swipe_at(40000, 240, 600, 240, 200, 400);   // a vertical list drag
    cinder_harness_set_budget_ms(50000);
    cinder_harness_run();

    check_eq(cinder_harness_count_between("cinder_tap", 29000, 39000), 1, "the tap was a tap");
    check_eq(cinder_harness_arg("cinder_tap", 0), 240, "…at the x it was aimed at");
    check_eq(cinder_harness_count_between("cinder_tap", 39000, 50000), 0,
             "the drag was NOT also delivered as a tap");
    check(cinder_harness_count_between("cinder_touch_drag", 39000, 50000) >= 4,
          "the drag streamed its travel");
    check(cinder_harness_count_between("cinder_touch_fling", 39000, 50000) >= 1,
          "…and ended in a fling");
}

// The Back swipe from the left edge. 14 of the owner's stopped at 70 to 98 px and did nothing
// (12-24). A short one is still nothing, and never the row swipe that queues a song.
static void s_edge_back(void) {
    healthy_device();
    cinder_harness_input_enable();
    cinder_harness_swipe_at(30000, 12, 400, 84, 404, 120);    // 72 px from the edge
    cinder_harness_swipe_at(35000, 12, 400, 52, 402, 120);    // 40 px: too short
    cinder_harness_swipe_at(40000, 200, 400, 290, 404, 120);  // from the middle: the row's own swipe
    cinder_harness_set_budget_ms(45000);
    cinder_harness_run();

    check_eq(cinder_harness_count_between("cinder_input", 29000, 34000), 1, "72 px from the edge is Back");
    check_eq(cinder_harness_count_between("cinder_swipe", 29000, 39000), 0, "and queues nothing");
    check_eq(cinder_harness_count_between("cinder_input", 34000, 39000), 0, "40 px is not Back");
    check_eq(cinder_harness_count_between("cinder_input", 39000, 45000), 0, "nor is a swipe from the middle");
    check_eq(cinder_harness_count_between("cinder_swipe", 39000, 45000), 1, "which is the row's");
}

// A swipe held and brought back before the finger lifts is a change of mind: the row went with it and
// came home, and the lift must neither queue the song nor play it (owner, 12-26). Nor may a Back
// swipe from the edge taken back act on what is under the thumb.
static void s_swipe_taken_back(void) {
    healthy_device();
    cinder_harness_input_enable();
    cinder_harness_script("cinder_swipe_track", 1);
    cinder_harness_drag_back_at(30000, 200, 400, 330, 404, 400);
    cinder_harness_drag_back_at(35000, 12, 400, 120, 404, 400);
    cinder_harness_tap_at(40000, 200, 400);                   // the next touch is a tap again
    cinder_harness_set_budget_ms(45000);
    cinder_harness_run();

    check_eq(cinder_harness_count_between("cinder_tap", 29000, 39000), 0, "a swipe taken back is not a tap");
    check_eq(cinder_harness_count_between("cinder_swipe", 29000, 39000), 0, "nor a swipe");
    check_eq(cinder_harness_count_between("cinder_input", 29000, 39000), 0, "nor Back");
    check_eq(cinder_harness_count_between("cinder_swipe_release", 29000, 34000), 1, "the row goes home");
    check_eq(cinder_harness_count_between("cinder_tap", 39000, 45000), 1, "the next tap is a tap");
}

// A finger that lands on a slider and then moves up is scrolling the page: the slider gives it back,
// and the page scrolls and glides as from anywhere else.
static void s_scroll_from_a_slider(void) {
    healthy_device();
    cinder_harness_input_enable();
    cinder_harness_script("cinder_scrub_hit", 1);
    cinder_harness_script("cinder_scrub_to", -2 /* CINDER_SCRUB_LET_GO */);
    cinder_harness_swipe_at(30000, 240, 600, 240, 200, 400);
    cinder_harness_set_budget_ms(40000);
    cinder_harness_run();

    check(cinder_harness_count_between("cinder_touch_drag", 29000, 40000) >= 4, "the page scrolled");
    check(cinder_harness_count_between("cinder_touch_fling", 29000, 40000) >= 1, "…and glided on");
    check_eq(cinder_harness_count_between("cinder_scrub_end", 29000, 40000), 0, "the slider was let go");
}

// Raw evdev codes are device-specific and the defaults are baked in from the NW-A50. This checks
// the decode: 116 is Power, 115/114 the volume rocker, 106/105 next/prev.
static void s_button_codes(void) {
    healthy_device();
    cinder_harness_input_enable();
    struct { long long at; int code; int btn; } keys[] = {
        {30000, 116, 11 /* POWER   */}, {32000, 115,  9 /* VOLUP   */},
        {34000, 114, 10 /* VOLDOWN */}, {36000, 106, 13 /* NEXT    */},
        {38000, 105, 14 /* PREV    */},
    };
    for (size_t i = 0; i < sizeof keys / sizeof *keys; i++) {
        cinder_harness_key_at(keys[i].at, keys[i].code, 1);
        cinder_harness_key_at(keys[i].at + 200, keys[i].code, 0);
    }
    cinder_harness_set_budget_ms(45000);
    cinder_harness_run();

    check(cinder_harness_count("cinder_input") >= 5, "every press reached the navigator");
    for (size_t i = 0; i < sizeof keys / sizeof *keys; i++) {
        char what[96];
        std::snprintf(what, sizeof what, "raw %d decoded to logical button %d",
                      keys[i].code, keys[i].btn);
        bool seen = false;
        for (int n = 0; n < cinder_harness_count("cinder_input"); n++)
            if (cinder_harness_arg("cinder_input", n) == keys[i].btn) seen = true;
        check(seen, what);
    }
}

// The volume rocker's auto-repeat, at the level the user feels it. `vol_ramp.h` has a self-test for
// the CURVE; this checks the app runs it — that a held rocker accelerates, that it stops the instant
// you let go, and that a rocker which never comes back up (a stuck key, or a release event that
// never arrives) gives up instead of driving the mixer for the rest of the session.
static void s_volume_ramp(void) {
    healthy_device();
    cinder_harness_input_enable();
    cinder_harness_key_at(30000, 115, 1);            // Vol+ down
    cinder_harness_key_at(36000, 115, 0);            // …released after six seconds
    cinder_harness_key_at(60000, 114, 1);            // Vol- down and NEVER released
    cinder_harness_set_budget_ms(120000);
    cinder_harness_run();

    // Vol+ = logical 9, Vol- = 10. The count in a one-second slice is the step rate.
    const int early = cinder_harness_count_between("cinder_input", 30000, 31500);
    const int late = cinder_harness_count_between("cinder_input", 34500, 36000);
    const int after_release = cinder_harness_count_between("cinder_input", 37000, 55000);
    std::printf("  .... %d steps in the first 1.5s of the hold, %d in the last 1.5s\n", early, late);
    check(early >= 1, "a held rocker repeats at all");
    check(late > early, "…and accelerates the longer it is held");
    check_eq(after_release, 0, "and stops dead on release");

    // The stuck rocker. VOL_REPEAT_MAX_MS gives up; without it a key that never releases would drive
    // the volume for the life of the process.
    int stuck_window = cinder_harness_count_between("cinder_input", 90000, 120000);
    std::printf("  .... %d steps 30s after a rocker that never came back up\n", stuck_window);
    check_eq(stuck_window, 0, "a stuck rocker gives up rather than repeating for ever");
}

// ── skipping tracks faster than PlayerService can answer ─────────────────────────────────────
// Reported: the player goes unresponsive after skipping several songs in quick succession, and
// carries on skipping by itself afterwards.
//
// The shape of it is in main.cpp rather than in any one call. `carry_out` runs on the RENDER thread
// — input_pump sits above cinder_render_tick in the same loop — and every transport action inside
// it is a synchronous Sony round trip. The stubs answer instantly, which is why nothing in this
// suite had ever seen it: with an infinitely fast PlayerService no amount of tapping can back the
// app up. `cinder_harness_script_delay` is what makes the device's own cost visible here. 400 ms is
// the measured SetTrackSequence round trip (docs/DEVICE_TESTS.md); NextTrack has not been timed
// separately, and the defect does not depend on the figure — anything above a frame reproduces it,
// and the pump interval alone puts a floor of one tick (20 ms lit, 250 ms dark) under every reply.
//
// This one is about the SEMANTICS of a burst: nothing is dropped below the cap, and opposing
// presses cancel instead of both being paid for.
static void s_rapid_skip(void) {
    healthy_device();
    cinder_harness_input_enable();
    // Five ▷▷ then two ◁ — a run through an album with a couple of overshoots corrected.
    static const long long acts[] = {2, 2, 2, 2, 2, 3, 3};   // CINDER_ACT_NEXT ×5, _PREV ×2
    cinder_harness_script_seq("cinder_input", acts, 7);
    cinder_harness_script_delay("cinder_audio_next_track", 400);
    cinder_harness_script_delay("cinder_audio_prev_track", 400);
    cinder_harness_script_delay("cinder_render_tick", 30);
    for (int i = 0; i < 7; i++) {
        cinder_harness_key_at(30000 + i * 150, i < 5 ? 106 : 105, 1);
        cinder_harness_key_at(30000 + i * 150 + 60, i < 5 ? 106 : 105, 0);
    }
    cinder_harness_set_budget_ms(60000);
    cinder_harness_run();

    const int fwd = cinder_harness_count("cinder_audio_next_track");
    const int back = cinder_harness_count("cinder_audio_prev_track");
    std::printf("  .... 5 forward + 2 back -> %d NextTrack, %d PrevTrack\n", fwd, back);
    check_eq(fwd, 3, "the burst is NET: five forward and two back is three forward");
    check_eq(back, 0, "…and the two it cancels cost no round trip at all");
    check(cinder_harness_count_between("cinder_clock_tick", 30000, 36000) >= 4,
          "housekeeping kept running through the burst");
}

// Settings > System > Updates, with "Check when Wi-Fi connects" off (its default). Check now is the
// user asking: it is asked once, link or no link, because the page says "Checking…" until it hears
// (audit of 3bcf057e). An install stages what was offered and never looks for another release.
static void update_tap(int act, int automatic, int checks, int stages) {
    healthy_device();
    cinder_harness_input_enable();
    const long long acts[] = {act, 0};
    cinder_harness_script_seq("cinder_input", acts, 2);
    cinder_harness_script("cinder_wifi_updates", automatic);
    cinder_harness_script("cinder_update_stage", -1);
    cinder_harness_key_at(30000, 106, 1);
    cinder_harness_key_at(30060, 106, 0);
    cinder_harness_set_budget_ms(40000);
    cinder_harness_run();
    check_eq(cinder_harness_count("cinder_update_check"), checks, "times GitHub was asked");
    check_eq(cinder_harness_count("cinder_update_stage"), stages, "times an update was fetched");
}
static void s_update_check(void)   { update_tap(69 /* CINDER_ACT_WIFI_UPDATE_CHECK */, 0, 1, 0); }
static void s_update_install(void) { update_tap(74 /* CINDER_ACT_WIFI_UPDATE_INSTALL */, 1, 0, 1); }

// ── FF / REW held: hold to seek (hold_seek.h) ──────────────────────────────────────────────────
// The FFI says whether the song can be moved about in (cinder_hold_seek) and where the release
// lands (cinder_hold_seek_end); what is checked here is what the shell does with the key.
static void hold_keys(void) {
    healthy_device();
    cinder_harness_input_enable();
    cinder_harness_script("cinder_hold_seek", 1);
    cinder_harness_script("cinder_hold_seek_end", 90000);
}

static void s_hold_seek_tap(void) {
    hold_keys();
    static const long long acts[] = {2, 3};                 // CINDER_ACT_NEXT, then _PREV
    cinder_harness_script_seq("cinder_input", acts, 2);
    cinder_harness_key_at(30000, 106, 1);
    cinder_harness_key_at(30300, 106, 0);
    cinder_harness_key_at(34000, 105, 1);
    cinder_harness_key_at(34060, 105, 0);
    cinder_harness_set_budget_ms(40000);
    cinder_harness_run();

    check_eq(cinder_harness_count_between("cinder_input", 30000, 30290), 0, "a press does nothing yet");
    check_eq(cinder_harness_count("cinder_input"), 2, "each tap is one skip, on its release");
    check_eq(cinder_harness_count("cinder_audio_next_track"), 1, "▷ skipped");
    check_eq(cinder_harness_count("cinder_audio_prev_track"), 1, "◁ skipped");
    check_eq(cinder_harness_count("cinder_audio_seek_ms"), 0, "and nothing was sought");
}

// With the screen off: the loop sleeps a second at a time, and must still wake for each step.
static void s_hold_seek_hold(void) {
    hold_keys();
    cinder_harness_key_at(25000, 116, 1);                   // Power: screen off
    cinder_harness_key_at(25100, 116, 0);
    cinder_harness_key_at(30000, 105, 1);
    cinder_harness_key_at(33000, 105, 0);
    static const long long acts[] = {10 /* CINDER_ACT_SLEEP */, 0};
    cinder_harness_script_seq("cinder_input", acts, 2);
    cinder_harness_set_budget_ms(40000);
    cinder_harness_run();

    const int moves = cinder_harness_count_between("cinder_hold_seek", 30400, 33000);
    std::printf("  .... %d steps in the 2.5 s after a hold began\n", moves);
    check(moves >= 18 && moves <= 22, "the bar moves every 120 ms, screen off");
    const int n = cinder_harness_count("cinder_hold_seek");
    check(n > 0 && cinder_harness_arg("cinder_hold_seek", n - 1) <= -2000, "backwards, and faster");
    check_eq(cinder_harness_count_between("cinder_render_tick", 30000, 33500), 0, "the screen stays off");
    check_eq(cinder_harness_count("cinder_hold_seek_end"), 1, "the release ends it");
    check_eq(cinder_harness_arg("cinder_hold_seek_end", 0), 1, "…with a seek");
    check_eq(cinder_harness_count("cinder_audio_seek_ms"), 1, "one seek");
    check_eq(cinder_harness_arg("cinder_audio_seek_ms", 0), 90000, "…to where the bar got");
    check_eq(cinder_harness_count("cinder_input"), 1, "and no skip (the one call is Power's)");
    check_eq(cinder_harness_count("cinder_audio_prev_track"), 0, "no PrevTrack either");
}

// The kernel's auto-repeat, on a unit that has it.
static void s_hold_seek_repeat(void) {
    hold_keys();
    cinder_harness_script("cinder_input", 2 /* CINDER_ACT_NEXT */);
    cinder_harness_key_at(30000, 106, 1);
    for (int t = 30100; t < 30400; t += 40) cinder_harness_key_at(t, 106, 2);
    cinder_harness_key_at(30400, 106, 0);
    cinder_harness_key_at(34000, 106, 1);
    for (int t = 34250; t < 36000; t += 40) cinder_harness_key_at(t, 106, 2);
    cinder_harness_key_at(36000, 106, 0);
    cinder_harness_set_budget_ms(40000);
    cinder_harness_run();

    check_eq(cinder_harness_count("cinder_input"), 1, "repeats skip nothing: one tap, one skip");
    check(cinder_harness_count_between("cinder_hold_seek", 34400, 34650) >= 1,
          "repeats do not restart the clock");
    check_eq(cinder_harness_count("cinder_audio_seek_ms"), 1, "the hold sought once");
}

// FM has the sound: the key acts on the press, as it did.
static void s_hold_seek_fm(void) {
    hold_keys();
    cinder_harness_script("cinder_tap", 40 /* CINDER_ACT_FM_POWER */);
    cinder_harness_script("cinder_fm_playing", 1);
    cinder_harness_tap_at(20000, 240, 400);
    cinder_harness_key_at(30000, 106, 1);
    cinder_harness_key_at(32000, 106, 0);
    cinder_harness_set_budget_ms(40000);
    cinder_harness_run();

    check_eq(cinder_harness_count("cinder_tuner_start"), 1, "FM came on");
    check_eq(cinder_harness_count_between("cinder_input", 30000, 30100), 1, "the press acted at once");
    check_eq(cinder_harness_count("cinder_input"), 1, "and the release did nothing");
    check_eq(cinder_harness_count("cinder_hold_seek"), 0, "nothing was asked to seek");
}

// What ends a hold with neither a skip nor a seek: Hold slid on, a song that changed, a key that
// never came back up.
static void s_hold_seek_ends(void) {
    hold_keys();
    cinder_harness_key_at(30000, 106, 1);
    cinder_harness_key_at(31000, 35, 1);                    // Hold on, key still down
    cinder_harness_key_at(31500, 106, 0);
    cinder_harness_key_at(32000, 35, 0);
    cinder_harness_key_at(50000, 105, 1);                   // never released
    cinder_harness_set_budget_ms(130000);
    cinder_harness_run();

    check_eq(cinder_harness_count("cinder_input"), 0, "no skip");
    check_eq(cinder_harness_count("cinder_audio_seek_ms"), 0, "no seek");
    check_eq(cinder_harness_count_between("cinder_hold_seek", 31100, 40000), 0, "Hold ended it");
    check_eq(cinder_harness_count("cinder_hold_seek_end"), 2, "each was ended once");
    check(cinder_harness_arg("cinder_hold_seek_end", 0) == 0
              && cinder_harness_arg("cinder_hold_seek_end", 1) == 0, "…leaving the song where it was");
    check(cinder_harness_count_between("cinder_hold_seek", 105000, 110000) > 0, "a minute is still a hold");
    check_eq(cinder_harness_count_between("cinder_hold_seek", 110100, 130000), 0, "past it, given up");
}

static void s_hold_seek_song_changed(void) {
    hold_keys();
    static const long long can[] = {1, 1, 0};
    cinder_harness_script_seq("cinder_hold_seek", can, 3);
    cinder_harness_key_at(30000, 106, 1);
    cinder_harness_key_at(33000, 106, 0);
    cinder_harness_set_budget_ms(40000);
    cinder_harness_run();

    check_eq(cinder_harness_count("cinder_hold_seek"), 3, "asked, moved once, told no");
    check_eq(cinder_harness_count("cinder_input"), 0, "no skip");
    check_eq(cinder_harness_count("cinder_audio_seek_ms"), 0, "no seek");
    check_eq(cinder_harness_count("cinder_hold_seek_end"), 1, "ended once");
    check_eq(cinder_harness_arg("cinder_hold_seek_end", 0), 0, "without seeking");
}

// ── ▷ and ◁ inside a file with a CUE sheet ─────────────────────────────────────────────────────
// One file holding a whole album: the FFI answers cinder_cue_skip with where the next (or earlier)
// CUE track starts, and the shell SEEKS there instead of asking PlayerService for another file.
// Without a sheet it answers -1 and the ordinary skip runs; rapid-skip above is that case.
static void s_cue_skip(void) {
    healthy_device();
    cinder_harness_input_enable();
    static const long long acts[] = {2, 3};                 // CINDER_ACT_NEXT, then _PREV
    cinder_harness_script_seq("cinder_input", acts, 2);
    static const long long cue[] = {125000, 60000};
    cinder_harness_script_seq("cinder_cue_skip", cue, 2);
    cinder_harness_key_at(30000, 106, 1);
    cinder_harness_key_at(30060, 106, 0);
    cinder_harness_key_at(34000, 105, 1);
    cinder_harness_key_at(34060, 105, 0);
    cinder_harness_set_budget_ms(40000);
    cinder_harness_run();

    check_eq(cinder_harness_count("cinder_audio_next_track"), 0, "▷ in a CUE file asks for no other file");
    check_eq(cinder_harness_count("cinder_audio_prev_track"), 0, "…and neither does ◁");
    const int n = cinder_harness_count("cinder_audio_seek_ms");
    check(n >= 2 && cinder_harness_arg("cinder_audio_seek_ms", n - 2) == 125000
                 && cinder_harness_arg("cinder_audio_seek_ms", n - 1) == 60000,
          "both seek to the CUE track the FFI named");
}

// The same burst from the GLASS rather than the side button, which is the case that wedges. A
// finger on the panel streams position frames for as long as it is down, and those frames arrive
// while the app is blocked inside the previous skip — so the drain loop's "read came back short"
// exit condition is never reached and input_pump ends when the USER stops, not when the events do.
// `swipe_at` with no travel is a real contact (down, eight position frames, up) where `tap_at` is
// the idealised four-event version.
//
// Before the fix, with the same 400 ms model: forty taps in four seconds left the app still issuing
// skips 13.1 s after the last one, and housekeeping — the paint's 1 Hz companion, which owns the
// now-playing poll, the sleep timer, the idle screen-off and the auto power-off — ran ONCE in
// fifteen seconds. That is the report.
static void s_rapid_skip_touch(void) {
    healthy_device();
    cinder_harness_input_enable();
    cinder_harness_script("cinder_tap", 2);                          // every tap = CINDER_ACT_NEXT
    cinder_harness_script_delay("cinder_audio_next_track", 400);
    cinder_harness_script_delay("cinder_render_tick", 30);
    for (int i = 0; i < 40; i++)
        cinder_harness_swipe_at(30000 + i * 100, 350, 692, 350, 692, 90);   // the NP skip button
    cinder_harness_set_budget_ms(70000);
    cinder_harness_run();

    const long long last_tap = 30000 + 39 * 100;
    const long long last_skip = cinder_harness_last_ms("cinder_audio_next_track");
    const int skips = cinder_harness_count("cinder_audio_next_track");
    const int house = cinder_harness_count_between("cinder_clock_tick", 30000, 45000);
    std::printf("  .... 40 taps -> %d skips; last skip %lld ms after the last tap\n",
                skips, last_skip - last_tap);
    std::printf("  .... housekeeping ticks over the 15s from the first tap: %d of 15\n", house);
    check(last_skip - last_tap <= 6000,
          "the player stops skipping soon after the thumb does, not seconds later");
    check(skips < 40, "the backlog is capped rather than banked in full");
    check(skips >= 8, "…but a real run of skips still moves the player a long way");
    check(house >= 10, "the frame loop kept its 1 Hz housekeeping through the burst");
}

// ── somebody ELSE unmounted /contents ────────────────────────────────────────────────────────
// We are not the only thing on this device that answers a USB cable. Sony's hagodaemon writes the
// contents partition into the mass-storage LUN and unmounts it on its own — `fsg_store_file
// file=/emmc@contents` in dmesg — and on the dev channel, where our auto-MSC is off, nothing on our
// side ever enters a session. So g_msc_active stays false, the exit path that remounts is never
// reached, and /contents stays gone for the rest of the boot: no music, no album art, no library,
// and no log either, because the log lives there too and its writes go to an inode with no name.
//
// Observed on device 2026-09-01, five minutes into a boot with the cable in. There is no cable
// EVENT here on purpose: the mount simply goes away underneath a running, healthy app, which is
// exactly how it presented.
static void s_contents_orphan(void) {
    healthy_device();
    cinder_harness_fs_write_at(60000, "/proc/mounts", kMountsNoContents);
    cinder_harness_set_budget_ms(120000);
    cinder_harness_run();

    const long long off = cinder_harness_first_ms(
        "system:/system/vendor/cinder/bin/cinder-msc off");
    const int offs = cinder_harness_count("system:/system/vendor/cinder/bin/cinder-msc off");
    std::printf("  .... unmounted at 60000ms -> reclaimed at %lldms (%d attempt(s))\n", off, offs);
    check_range(off, 60000, 70000, "took /contents back within a few seconds of losing it");
    check_eq(offs, 1, "…once, because it worked — not once a second for the rest of the boot");
    check_eq(cinder_harness_count("system:/system/vendor/cinder/bin/cinder-msc on"), 0,
             "and never handed the volume OUT, which is not what happened");
    // The library was read from the volume that went away, so it has to be re-read from the one
    // that came back — otherwise the app is mounted but still showing an empty shelf.
    check(cinder_harness_count("cinder_db_open") >= 2, "reopened the library after the remount");
}

// A session WE started must be left alone. Same shape as the reclaim above — /contents unmounted,
// app running — but this time it is unmounted BECAUSE we asked for it, which is the one case where
// taking it back would break the thing the user is doing (a transfer they can see on the PC).
static void s_contents_orphan_not_ours(void) {
    healthy_device();
    // Cable in at 30 s, and stay: auto-MSC hands the volume over and the session stays open.
    cinder_harness_fs_write_at(30000, "/sys/class/power_supply/usb/online", "1\n");
    cinder_harness_fs_write_at(30000, "/sys/class/power_supply/usb/present", "1\n");
    cinder_harness_fs_write_at(30000, "/sys/class/android_usb/android0/state", "CONFIGURED\n");
    cinder_harness_set_budget_ms(120000);
    cinder_harness_run();

    const int on  = cinder_harness_count("system:/system/vendor/cinder/bin/cinder-msc on");
    const int off = cinder_harness_count("system:/system/vendor/cinder/bin/cinder-msc off");
    std::printf("  .... %d handover(s), %d reclaim(s) over a 90s session\n", on, off);
    check_eq(on, 1, "handed the volume over when the cable went in");
    check_eq(off, 0, "and did NOT take it back underneath the user's own transfer");
}

// ── "it does not pick up music I just copied on" — the half that is not device-gated ─────────
// The oldest open user-visible bug in the project has two halves. Somebody has to ask
// MediaStoreService to RE-SCAN so the database changes at all — that is device-gated, it needs the
// MediaStoreClient vtable recovered, and it is deliberately not guessed. But the second half is
// ours: once the database HAS changed, the app has to notice and reload.
//
// `db_sig.h` is the rule (it covers the DB, its -wal and its -journal, and mtime AND size AND inode
// for each, because a SQLite writer can leave any one of them untouched across a commit) and it has
// a ten-case self-test. This is the other question: does the app RUN it, on a timer, and does
// noticing actually reload the library.
static void s_library_changed(void) {
    healthy_device();
    cinder_harness_fs_write("/db/MTPDB.dat", "the library as it was at boot");
    // …and something writes to it a minute in, the way a completed MediaStore scan would.
    cinder_harness_fs_write_at(60000, "/db/MTPDB.dat",
                               "the library with the album you just copied on, which is longer");
    cinder_harness_set_budget_ms(120000);
    cinder_harness_run();

    check_eq(cinder_harness_count_between("cinder_db_open", 0, 5000), 1, "opened once at boot");
    const int reopened = cinder_harness_count_between("cinder_db_open", 60000, 90000);
    std::printf("  .... reloaded %d time(s) within 30s of the database changing\n", reopened);
    check(reopened >= 1, "the library was reloaded after the database changed underneath it");
    check_range(reopened, 1, 3, "…once, not on every poll after");
    check_eq(cinder_harness_count_between("cinder_db_open", 95000, 120000), 0,
             "and it settles again rather than reloading for ever");
}

// ── a scan that finds nothing must not rebuild the library ───────────────────────────────────
//
// Sony's scanner rewrites /db/MTPDB.dat's indexes on every Scan(), so the file's stat moves even
// when no row did (measured 2026-09-28: 13 scans, every row byte-identical, 21 header/sqlite_master
// bytes different). Keyed on the stat alone, each of those was a full rebuild plus a 4.6 MB snapshot
// write. The content signature is scripted constant here: the rows never change, only the file.
// The FIRST touch after boot still rebuilds — the boot open does not fingerprint (it would delay the
// library), so there is no baseline yet, and "unknown" means rebuild. Every touch after that is free.
static void s_library_touched_not_changed(void) {
    healthy_device();
    cinder_harness_script("cinder_db_content_signature", 42);
    cinder_harness_fs_write("/db/MTPDB.dat", "the library");
    cinder_harness_fs_write_at(60000, "/db/MTPDB.dat", "the library, indexes rebuilt");
    cinder_harness_fs_write_at(90000, "/db/MTPDB.dat", "the library, indexes rebuilt again");
    cinder_harness_fs_write_at(120000, "/db/MTPDB.dat", "the library, indexes rebuilt a third time");
    cinder_harness_set_budget_ms(180000);
    cinder_harness_run();

    check_eq(cinder_harness_count_between("cinder_db_open", 0, 5000), 1, "opened once at boot");
    check_eq(cinder_harness_count_between("cinder_db_open", 60000, 85000), 1,
             "the first touch after boot rebuilds once (no baseline yet)");
    const int later = cinder_harness_count_between("cinder_db_open", 85000, 180000);
    std::printf("  .... %d rebuild(s) for two later touches with unchanged rows\n", later);
    check_eq(later, 0, "a rewritten store whose rows did not change is not rebuilt");
}

// ── a rescan must not freeze the screen ──────────────────────────────────────────────────────
// Settings ▸ Database, then the campaign that watches the store. Reading the store takes 250-300 ms
// on the player and was done by the frame loop, twice every 10 s, moved or not (the owner's log,
// 12-24). Three seconds a read here, so that one on the frame loop's thread shows in the 1 Hz tick.
static void s_rescan_keeps_drawing(void) {
    healthy_device();
    cinder_harness_input_enable();
    cinder_harness_fs_write("/db/MTPDB.dat", "the library");
    cinder_harness_fs_write_at(45000, "/db/MTPDB.dat", "the library, indexes rebuilt");
    cinder_harness_script("cinder_db_content_signature", 42);
    cinder_harness_script_delay("cinder_db_content_signature", 3000);
    cinder_harness_script("cinder_tap", 45 /* CINDER_ACT_LIBRARY_RESCAN */);
    cinder_harness_tap_at(40000, 240, 400);
    cinder_harness_set_budget_ms(190000);
    cinder_harness_run();

    const int ticks = cinder_harness_count_between("cinder_clock_tick", 40000, 160000);
    const int reads = cinder_harness_count_between("cinder_db_content_signature", 40000, 190000);
    const int scans = cinder_harness_count("pst:MediaScanner::Scan");
    std::printf("  .... %d of 120 ticks, %d read(s) of the store, %d scan(s)\n", ticks, reads, scans);
    check(ticks >= 115, "the frame loop never waited for the store to be read");
    check_range(reads, 1, 3, "the store is read when its file moves, not at every check");
    check(scans >= 3, "the campaign still ran: the scan asked for and the ones that confirm it");
}

// ── early suspend (stage 1) is on by default, and 0 turns it off ─────────────────────────────
// Screen dark from 30 s, nothing playing. Boot grace 180 s + the 60 s default threshold puts the
// `mem` write at ~240 s. The wakelock must be taken first (a bare `mem` arms autosleep).
static void suspend_fixture(void) {
    healthy_device();
    cinder_harness_script("cinder_get_screen_off_s", 30);
    cinder_harness_fs_write("/sys/power/state", "");
    cinder_harness_fs_write("/sys/power/wake_lock", "");
    cinder_harness_fs_write("/sys/power/wake_unlock", "");
    cinder_harness_set_budget_ms(300000);
}

static void s_suspend_by_default(void) {
    suspend_fixture();
    cinder_harness_run();
    char st[16] = {0}, wl[16] = {0};
    cinder_harness_fs_read("/sys/power/state", st, sizeof st);
    cinder_harness_fs_read("/sys/power/wake_lock", wl, sizeof wl);
    check(std::strncmp(st, "mem", 3) == 0, "with no config file, stage 1 wrote `mem` to /sys/power/state");
    check(std::strncmp(wl, "cinder", 6) == 0, "…holding the `cinder` wakelock, so it cannot reach RAM");
}

// Stage 1 from ~240 s on the cable; the cable comes out at 280 s. The USB port's own handler is
// parked by early suspend and never powers the PHY down, so the app must step out of the chain
// (`on`) for ~15 s and then go back in (`mem`). Two budgets: one ends inside the window, one after.
static void unplug_fixture(long long budget) {
    suspend_fixture();
    cinder_harness_fs_write("/sys/class/power_supply/usb/online", "1\n");
    cinder_harness_fs_write_at(280000, "/sys/class/power_supply/usb/online", "0\n");
    cinder_harness_set_budget_ms(budget);
}

static void s_suspend_unplug_steps_out(void) {
    unplug_fixture(288000);
    cinder_harness_run();
    char st[16] = {0};
    cinder_harness_fs_read("/sys/power/state", st, sizeof st);
    check(std::strncmp(st, "on", 2) == 0, "a cable pulled during stage 1 steps the SoC out of it");
}

static void s_suspend_unplug_goes_back(void) {
    unplug_fixture(330000);
    cinder_harness_run();
    char st[16] = {0};
    cinder_harness_fs_read("/sys/power/state", st, sizeof st);
    check(std::strncmp(st, "mem", 3) == 0, "…and goes back in once the port has let go");
}

// Stage 2 (suspend to RAM) is on by default since 2026-10-24 and has Sony's interlocks: the wakelock
// is released only off the cable, with nothing audible, and not with `no_ram_suspend`.
static bool ram_unlocked(void) {
    char wu[16] = {0};
    cinder_harness_fs_read("/sys/power/wake_unlock", wu, sizeof wu);
    return std::strncmp(wu, "cinder", 6) == 0;
}
static void s_ram_suspend_opt_in(void) {
    suspend_fixture();
    cinder_harness_fs_write("/sys/module/icx_pm_helper/parameters/icx_bid2", "0\n");
    cinder_harness_run();
    check(ram_unlocked(), "idle, off the cable: the wakelock is released");
    check_eq(cinder_harness_count("system:/system/vendor/cinder/bin/cinder-power usbid3"), 1,
             "…after telling the kernel to resume the USB port as a device, once");
}
// A longer key and a comment in the one settings file must not turn it off.
static void s_ram_suspend_conf(void) {
    suspend_fixture();
    cinder_harness_fs_write("/contents/cinder_advanced.conf", "# no_ram_suspend\nno_ram_suspend_x\n");
    cinder_harness_run();
    check(ram_unlocked(), "a comment and a longer key: stage 2 still runs");
}
static void s_ram_suspend_conf_off(void) {
    suspend_fixture();
    cinder_harness_fs_write("/contents/cinder_advanced.conf", "no_ram_suspend\n");
    cinder_harness_run();
    check(!ram_unlocked(), "no_ram_suspend in cinder_advanced.conf: stage 2 does not run");
}
static void s_ram_suspend_default_off(void) {
    suspend_fixture();
    cinder_harness_fs_write("/contents/cinder_no_ram_suspend", "");
    cinder_harness_run();
    check(!ram_unlocked(), "the old empty file still turns it off");
}
static void s_ram_suspend_not_on_cable(void) {
    suspend_fixture();
    cinder_harness_fs_write("/sys/class/power_supply/usb/online", "1\n");
    cinder_harness_run();
    check(!ram_unlocked(), "on the cable: the wakelock is kept");
}
// Reading any icx_pm_helper file while the kernel restarts hangs the player for good (12-23), so the
// resume counter is left alone until the wakelock goes, the only time it can change.
static const char kRc[] = "/sys/devices/platform/icx_pm_helper/resume_count";
static void s_resume_count_left_alone(void) {
    suspend_fixture();
    cinder_harness_fs_write(kRc, "3\n");
    cinder_harness_fs_write("/sys/class/power_supply/usb/online", "1\n");
    cinder_harness_run();
    char st[16] = {0};
    cinder_harness_fs_read("/sys/power/state", st, sizeof st);
    check(std::strncmp(st, "mem", 3) == 0, "stage 1 reached on the cable");
    check_eq(cinder_harness_count((std::string("fopen:") + kRc).c_str()), 0, "the resume counter was never read");
}
// …and a resume is still seen: the counter moves after the wakelock went, and the SoC is brought out.
static void s_ram_resume_seen(void) {
    suspend_fixture();
    cinder_harness_fs_write(kRc, "3\n");
    cinder_harness_fs_write_at(290000, kRc, "4\n");
    cinder_harness_set_budget_ms(293000);   // it goes idle again 5 s after the resume
    cinder_harness_run();
    check(ram_unlocked(), "the wakelock went first");
    char st[16] = {0};
    cinder_harness_fs_read("/sys/power/state", st, sizeof st);
    check(std::strncmp(st, "on", 2) == 0, "the resume is noticed and early suspend is left");
}
// …also when Power is what woke it: the key takes the wakelock back before the next tick, so the
// counter is owed one more read. eint_sta is read only when a resume was seen.
static void s_ram_resume_by_key(void) {
    suspend_fixture();
    cinder_harness_input_enable();
    cinder_harness_fs_write("/sys/devices/platform/icx_pm_helper/eint_sta", "0\n");
    cinder_harness_fs_write(kRc, "3\n");
    cinder_harness_fs_write_at(195400, kRc, "4\n");
    cinder_harness_key_at(195400, 116, 1);
    cinder_harness_key_at(195530, 116, 0);
    cinder_harness_set_budget_ms(199400);
    cinder_harness_run();
    check(ram_unlocked(), "the wakelock went first");
    check_eq(cinder_harness_count("fopen:/sys/devices/platform/icx_pm_helper/eint_sta"), 1, "the resume is noticed after the key");
}
static void s_ram_suspend_not_while_playing(void) {
    suspend_fixture();
    cinder_harness_script("cinder_audio_is_playing", 1);
    cinder_harness_run();
    check(!ram_unlocked(), "music playing: stage 1 may run, the wakelock is kept");
}

// ── headphones going back in their case are not a strike against stage 1 (owner's log 11-09) ─
// Music over Bluetooth with the screen dark, so stage 1 runs on the link. At 260 s the link goes;
// at 300 s it is back and the music still plays. Only a drop nobody asked for strikes stage 1 off
// for the boot: one that comes straight after the headphones sent PAUSE is them being put away.
static void bt_drop_run(bool paused_first) {
    suspend_fixture();
    cinder_harness_input_enable();
    cinder_harness_script("cinder_audio_is_playing", 1);
    cinder_harness_bt_set_radio(1);
    cinder_harness_bt_add_paired("Buds", 0x42);
    cinder_harness_bt_self_connect_at(5000);
    // The stub UI answers each key in turn: Power darkens the screen by hand (so a headphone key
    // later does not light it), PAUSE does nothing more here, PLAY after the reconnect plays.
    const long long acts_paused[] = { 10 /* SLEEP */, 0, 1 /* PLAYPAUSE */ };
    const long long acts_plain[]  = { 10, 1 };
    if (paused_first) cinder_harness_script_seq("cinder_input", acts_paused, 3);
    else              cinder_harness_script_seq("cinder_input", acts_plain, 2);
    cinder_harness_key_at(20000, 116, 1);
    cinder_harness_key_at(20100, 116, 0);
    if (paused_first) {
        cinder_harness_key_at(259700, 201, 1);   // AVRCP PAUSECD, 0.3 s before the link goes
        cinder_harness_key_at(259750, 201, 0);
    }
    cinder_harness_key_at(330000, 200, 1);       // PLAYCD once they are back
    cinder_harness_key_at(330050, 200, 0);
    cinder_harness_bt_drop_at(260000);
    cinder_harness_set_budget_ms(420000);
    cinder_harness_run();
    check(cinder_harness_bt_connected(), "the reconnect ladder brought the link back");
}
static const char* power_state(void) {
    static char st[16];
    std::memset(st, 0, sizeof st);
    cinder_harness_fs_read("/sys/power/state", st, sizeof st);
    return st;
}
static void s_bt_drop_strikes(void) {
    bt_drop_run(false);
    check(std::strncmp(power_state(), "mem", 3) != 0,
          "a link lost mid-music stops stage 1 on Bluetooth for the boot");
}
static void s_bt_case_no_strike(void) {
    bt_drop_run(true);
    check(std::strncmp(power_state(), "mem", 3) == 0,
          "headphones that paused and then left: stage 1 runs on the next link");
}

// ── a respawned run brings itself up: appmgr only foregrounds the first ──────────────────────
static void s_respawn_brings_up(void) {
    healthy_device();
    ::setenv("CINDER_RESPAWN", "1", 1);
    cinder_harness_set_budget_ms(30000);
    cinder_harness_run();
    ::unsetenv("CINDER_RESPAWN");
    check_eq(cinder_harness_count("easel:OnForeground"), 0, "the fake appmgr did not foreground it");
    check_eq(cinder_harness_count("cinder_db_open"), 1, "…and it opened the library anyway, once");
}

// ── the receiver holds the SoC out of early suspend (#64) ────────────────────────────────────
static void s_rx_holds_stage1(void) {
    suspend_fixture();
    cinder_harness_bt_set_radio(1);
    cinder_harness_rx_service_enable(1);
    cinder_harness_state_set("rx_on", 0);
    cinder_harness_state_set_at(18000, "rx_on", 1);
    cinder_harness_run();
    check(cinder_harness_count("rx:RequestStartConnectWait") >= 1, "receiver mode was entered");
    check(std::strncmp(power_state(), "mem", 3) != 0,
          "screen dark in receiver mode: stage 1 never wrote `mem`");
}

// ── USB-DAC lets the player sleep again ──────────────────────────────────────────────────────
// A computer streams from 18 s. While it does, the SoC stays out of early suspend; once the session
// is over, by the switch or by the cable, a dark player must reach it like any other idle one.
static const char* const kDacOff = "system:/system/vendor/cinder/bin/cinder-msc dac-off";
static void usb_dac_fixture(bool script_stream = true) {
    suspend_fixture();
    cinder_harness_fs_write("/sys/class/power_supply/usb/online", "1\n");
    cinder_harness_input_enable();
    if (script_stream) cinder_harness_script("uac:freq", 48000);
    cinder_harness_script("cinder_tap", 18 /* CINDER_ACT_USBDAC_LDAC */);
    cinder_harness_state_set("usb_dac", 0);
    cinder_harness_state_set_at(18000, "usb_dac", 1);
    cinder_harness_tap_at(18100, 360, 396);
}
static void s_usb_dac_holds_stage1(void) {
    usb_dac_fixture();
    cinder_harness_run();
    check(cinder_harness_count("Uac::Start") >= 1, "USB-DAC was entered");
    check(std::strncmp(power_state(), "mem", 3) != 0, "a streaming computer keeps the SoC out of stage 1");
    check_eq(cinder_harness_count(kDacOff), 0, "and nothing ends the session");
}
static void s_usb_dac_stopped_sleeps(void) {
    usb_dac_fixture();
    cinder_harness_state_set_at(40000, "usb_dac", 0);
    cinder_harness_tap_at(40100, 360, 396);
    cinder_harness_run();
    check(cinder_harness_count("Uac::Start") >= 1, "USB-DAC was entered");
    check(cinder_harness_count(kDacOff) >= 1, "and left with the switch");
    check(std::strncmp(power_state(), "mem", 3) == 0, "the dark player then reaches stage 1");
}

// The cable comes out while the computer streams, and nobody presses Stop.
static void s_usb_dac_unplugged_sleeps(void) {
    usb_dac_fixture();
    cinder_harness_fs_write_at(40000, "/sys/class/power_supply/usb/online", "0\n");
    cinder_harness_run();
    check(cinder_harness_count("Uac::Start") >= 1, "USB-DAC was entered");
    check_eq(cinder_harness_count(kDacOff), 1, "the pulled cable ends the session, once");
    check_range(cinder_harness_first_ms(kDacOff), 49000, 53000, "ten seconds after it came out");
    check(std::strncmp(power_state(), "mem", 3) == 0, "the dark player then reaches stage 1");
}

// The listener reports the host's first format before the next status poll.
static void s_usb_dac_tells_the_format(void) {
    usb_dac_fixture();
    cinder_harness_script("uac:from_ms", 25000);
    cinder_harness_run();
    check(cinder_harness_first_ms("cinder_set_usb_dac_format") >= 0,
          "the page is told there is no stream yet");
    const int n = cinder_harness_count("cinder_set_usb_dac_format");
    check_eq(cinder_harness_arg("cinder_set_usb_dac_format", 0), 0, "…with a rate of 0");
    check_eq(cinder_harness_arg("cinder_set_usb_dac_format", n - 1), 48000,
             "and then what the computer sends");
}

static void s_usb_dac_poll_updates_format_without_listener(void) {
    usb_dac_fixture(false);
    cinder_harness_script("uac:add_listener_rc", -1);
    cinder_harness_state_set("uac:freq", 0);
    cinder_harness_state_set_at(25000, "uac:freq", 44100);
    cinder_harness_state_set_at(35000, "uac:freq", 96000);
    cinder_harness_run();
    check_eq(cinder_harness_arg("Uac::AddListener", 0), -1, "Sony rejected the format listener");
    const int n = cinder_harness_count("cinder_set_usb_dac_format");
    bool saw_first_rate = false;
    for (int i = 0; i < n; i++)
        if (cinder_harness_arg("cinder_set_usb_dac_format", i) == 44100) saw_first_rate = true;
    check(saw_first_rate, "the first stream rate reaches the page");
    check_eq(cinder_harness_arg("cinder_set_usb_dac_format", n - 1), 96000,
             "a later rate change reaches the page");
    check_eq(cinder_harness_count("Uac::Start"), 2,
             "the display-only poll does not restart the open audio renderer");
}

// Low latency: llusbdac plays to the jack from the kernel, so Sony's renderer never starts and only
// the module's own line says that sound is playing.
static const char* const kLlLine = "/proc/llusbdac";
static void ll_dac_fixture(void) {
    usb_dac_fixture();
    cinder_harness_script("cinder_get_usb_dac_low_latency", 1);
    cinder_harness_script("uac:freq", 0);   // the module has the port: Sony's service sees no stream
    cinder_harness_fs_write_at(19000, kLlLine, "state=streaming rate=48000 bits=24 frames=1\n");
}
static void s_ll_dac_holds_stage1(void) {
    ll_dac_fixture();
    cinder_harness_run();
    const auto loaded = cinder_harness_first_ms("system:/system/vendor/cinder/bin/cinder-msc llusbdac");
    check(loaded >= 0, "the module was loaded");
    check(cinder_harness_last_ms("Uac::GetStatus") < loaded, "Sony polling stops when the module takes over");
    check_eq(cinder_harness_count("Uac::Start"), 0, "Sony's renderer was not started");
    check(std::strncmp(power_state(), "mem", 3) != 0, "a computer streaming at low latency keeps the SoC out of stage 1");
}
static void s_ll_dac_idle_sleeps(void) {
    ll_dac_fixture();
    cinder_harness_fs_write_at(40000, kLlLine, "state=idle rate=48000 bits=24 frames=9\n");
    cinder_harness_run();
    check(std::strncmp(power_state(), "mem", 3) == 0, "a computer that went quiet lets the dark player sleep");
}
static void s_ll_dac_stopped_sleeps(void) {
    ll_dac_fixture();                    // the line stays, as if the module did not unload
    cinder_harness_state_set_at(40000, "usb_dac", 0);
    cinder_harness_tap_at(40100, 360, 396);
    cinder_harness_run();
    check(cinder_harness_count(kDacOff) >= 1, "left with the switch");
    check(std::strncmp(power_state(), "mem", 3) == 0, "the dark player then reaches stage 1");
}
// Standard, then low latency, then standard again, with Sony refusing the listener: each mode opens
// its own path, and the status poll (stopped under low latency) comes back for the rate.
static void s_usb_dac_changes_mode(void) {
    usb_dac_fixture(false);
    static const long long low[] = {0, 1, 0};           // asked once per engage
    cinder_harness_script_seq("cinder_get_usb_dac_low_latency", low, 3);
    cinder_harness_script("uac:add_listener_rc", -1);
    cinder_harness_state_set("uac:freq", 48000);
    static const long long flips[] = {30000, 40000, 50000, 60000};
    for (int i = 0; i < 4; i++) {
        // The switch and its action in the same instant, or the status poll sees the new state first.
        cinder_harness_state_set_at(flips[i], "usb_dac", i & 1);
        cinder_harness_tap_at(flips[i], 360, 396);
    }
    cinder_harness_state_set_at(70000, "uac:freq", 96000);
    cinder_harness_set_budget_ms(80000);
    cinder_harness_run();

    static const char* const kLoad = "system:/system/vendor/cinder/bin/cinder-msc llusbdac";
    check(cinder_harness_count_between("Uac::Start", 18000, 30000) >= 1, "standard: Sony's renderer");
    check_eq(cinder_harness_count_between(kLoad, 40000, 50000), 1, "low latency: the module");
    // (The status poll may start the renderer in the frame between the fake's switch and its action.)
    check_eq(cinder_harness_count_between("Uac::Start", cinder_harness_last_ms(kLoad), 50000), 0, "…and no renderer after it");
    check_eq(cinder_harness_count_between("Uac::GetStatus", 42000, 50000), 0, "…nor any polling");
    check(cinder_harness_count_between("Uac::Start", 60000, 80000) >= 1, "standard again: the renderer");
    check_eq(cinder_harness_count_between(kLoad, 60000, 80000), 0, "…not the module");
    const int n = cinder_harness_count("cinder_set_usb_dac_format");
    check_eq(cinder_harness_arg("cinder_set_usb_dac_format", n - 1), 96000, "a later rate still reaches the page");
}

// The computer's sound goes to Bluetooth headphones: Cinder's own bridge has the stream.
static void s_bt_dac_holds_stage1(void) {
    usb_dac_fixture();
    cinder_harness_bt_set_radio(1);
    cinder_harness_bt_add_paired("Buds", 0x42);
    cinder_harness_bt_self_connect_at(5000);
    cinder_harness_run();
    check(cinder_harness_bt_connected(), "the headphones are connected");
    check_eq(cinder_harness_count("Uac::Start"), 0, "Sony's renderer was not started");
    check(cinder_harness_count("Uac::GetStatus") >= 1, "the computer's stream is watched");
    check(std::strncmp(power_state(), "mem", 3) != 0, "a computer streaming to Bluetooth keeps the SoC out of stage 1");
}

// …and goes back in: the computer has its sound card again without a press. A charger does not count.
static const char* const kGadget = "/sys/class/android_usb/android0/state";
static int dac_starts_after(long long ms) { return cinder_harness_count_between("Uac::Start", ms, 1000000); }
static void s_usb_dac_comes_back(void) {
    usb_dac_fixture();
    cinder_harness_fs_write_at(40000, "/sys/class/power_supply/usb/online", "0\n");
    cinder_harness_fs_write_at(40000, kGadget, "DISCONNECTED\n");
    cinder_harness_fs_write_at(55000, "/sys/class/power_supply/usb/online", "1\n");
    cinder_harness_fs_write_at(70000, kGadget, "CONFIGURED\n");
    cinder_harness_set_budget_ms(85000);
    cinder_harness_run();
    check_eq(cinder_harness_count_between("Uac::Start", 41000, 70000), 0, "a charger starts nothing");
    check(dac_starts_after(70000) >= 1, "a computer starts USB-DAC again");
    check_eq(cinder_harness_count(kDacOff), 1, "and it stays on");
}

// ── a dead Sony IPC restarts Cinder, once per boot ───────────────────────────────────────────
static void ipc_death_fixture(void) {
    healthy_device();
    cinder_harness_bt_set_radio(1);
    cinder_harness_rx_service_enable(1);
    cinder_harness_rx_fault_ldac(1);
    cinder_harness_state_set("rx_on", 0);
    cinder_harness_state_set_at(18000, "rx_on", 1);
    cinder_harness_set_budget_ms(40000);
}
static const char* const kRestart = "system:/system/vendor/cinder/bin/cinder-power restart";
static void s_ipc_dead_restarts(void) {
    ipc_death_fixture();
    cinder_harness_run();
    check_eq(cinder_harness_count("ipc:restart"), 1, "one restart was asked for, not one a tick");
    check_eq(cinder_harness_arg("ipc:restart", 0), 43, "with the launcher's restart code");
    // Skipped, the old session keeps the one Music track and the new Cinder can play nothing.
    const long long let_go = cinder_harness_first_ms("cinder_audio_shutdown");
    check(let_go >= 0 && let_go <= cinder_harness_first_ms("ipc:restart"), "Sony's player is let go first");
}
// The Cinder before this one could not let Sony's player go: a new Cinder has no sound either.
static void s_ipc_player_still_held(void) {
    healthy_device();
    cinder_harness_fs_write("/tmp/cinder_ipc_restarted", "held");
    cinder_harness_set_budget_ms(700000);
    cinder_harness_run();
    check_eq(cinder_harness_count("ipc:restart"), 0, "not Cinder again");
    check_range(cinder_harness_first_ms(kRestart), 600000, 610000, "the player, once it is up ten minutes");
}
static void s_ipc_player_let_go(void) {
    healthy_device();
    cinder_harness_fs_write("/tmp/cinder_ipc_restarted", "free");
    cinder_harness_set_budget_ms(700000);
    cinder_harness_run();
    check_eq(cinder_harness_count("cinder_set_ipc_dead"), 0, "nothing is wrong");
    check_eq(cinder_harness_count(kRestart), 0, "and nothing restarts");
}
static long long last_banner(void) {
    const int n = cinder_harness_count("cinder_set_ipc_dead");
    return n ? cinder_harness_arg("cinder_set_ipc_dead", n - 1) : 0;
}
static void s_ipc_dead_restarts_once_a_boot(void) {
    ipc_death_fixture();
    cinder_harness_fs_write("/tmp/cinder_ipc_restarted", "");
    cinder_harness_run();
    check_eq(cinder_harness_count("ipc:restart"), 0, "already restarted this boot");
    check_eq(cinder_harness_count(kRestart), 0, "and the player is not up ten minutes yet");
    check_eq(last_banner(), 2, "so the banner asks the owner");
}
// The second death in a boot: the whole player restarts, once it has been up ten minutes. Here the
// helper always fails, so it is also tried again, slowly, and the owner is asked meanwhile.
static void s_ipc_dead_restarts_the_player(void) {
    ipc_death_fixture();
    cinder_harness_fs_write("/tmp/cinder_ipc_restarted", "");
    cinder_harness_set_budget_ms(1300000);
    cinder_harness_run();
    const long long at = cinder_harness_first_ms(kRestart);
    std::printf("  .... the player restarts at %lldms\n", at);
    check_range(at, 600000, 610000, "not in the first ten minutes of a boot");
    check_range(cinder_harness_count(kRestart), 2, 3, "a helper that failed is tried again every 5 min");
    check_eq(cinder_harness_count("ipc:restart"), 0, "Cinder itself is not restarted again");
    check_eq(last_banner(), 2, "a restart that failed asks the owner");
    const int n = cinder_harness_count("cinder_set_ipc_dead");
    check(n >= 3 && cinder_harness_arg("cinder_set_ipc_dead", 2) == 1, "RESTARTING before it goes");
}
static void s_ipc_dead_unproven_boot(void) {
    ipc_death_fixture();
    cinder_harness_fs_write("/tmp/cinder_ipc_restarted", "");
    cinder_harness_fs_mkdir("/data/cinder/bootcount");   // a write to it fails
    cinder_harness_set_budget_ms(1300000);
    cinder_harness_run();
    check_eq(cinder_harness_count(kRestart), 0, "never with the bad-boot counter still set");
}
static void s_ipc_dead_then_usb(void) {
    ipc_death_fixture();
    cinder_harness_fs_write("/tmp/cinder_ipc_restarted", "");
    plug_into_pc_at(60000);
    cinder_harness_set_budget_ms(300000);
    cinder_harness_run();
    check_eq(cinder_harness_count("cinder_show_usb_storage"), 0, "no USB storage it cannot hand over");
}
static void s_ipc_dead_waits_for_usb(void) {
    ipc_death_fixture();
    cinder_harness_state_set_at(18000, "rx_on", 0);
    cinder_harness_state_set_at(120000, "rx_on", 1);
    cinder_harness_fs_write("/tmp/cinder_ipc_restarted", "");
    plug_into_pc_at(60000);
    cinder_harness_set_budget_ms(900000);
    cinder_harness_run();
    check_eq(cinder_harness_count("cinder_show_usb_storage"), 1, "the drive is with the PC");
    check(cinder_harness_count("cinder_set_ipc_dead") >= 1, "and the IPC died meanwhile");
    check_eq(cinder_harness_count(kRestart), 0, "so the player does not restart under it");
}


// ── Sony's volume service is told the jack level, once it settles (owner's log 11-09) ─────────
// The service keeps its own copy and writes it back on a wake or a route change; told nothing, its
// stale 58 came back over Cinder's 37-40 after every Bluetooth disconnect and wake.
static void s_volume_tells_service(void) {
    healthy_device();
    cinder_harness_script("cinder_settings_load", 3);   // bit 1: a saved level, so boot WRITES the mixer
    cinder_harness_script("cinder_get_volume", 40);
    cinder_harness_set_budget_ms(15000);
    cinder_harness_run();
    const int n = cinder_harness_count("cinder_volume_service_set");
    check(n >= 1, "the restored jack level reaches Sony's volume service");
    check(n <= 2, "…once it settles, not once a frame");
    if (n) check_eq(cinder_harness_arg("cinder_volume_service_set", n - 1), 40, "…as the level the mixer has");
}
static void s_volume_service_not_on_bt(void) {
    healthy_device();
    cinder_harness_script("cinder_settings_load", 3);
    cinder_harness_script("cinder_get_volume", 40);
    cinder_harness_script("cinder_get_bt_route", 1);
    cinder_harness_set_budget_ms(15000);
    cinder_harness_run();
    check_eq(cinder_harness_count("cinder_volume_service_set"), 0,
             "on Bluetooth the service's jack copy is left alone");
}

static void s_suspend_off_by_file(void) {
    suspend_fixture();
    cinder_harness_fs_write("/contents/cinder_suspend_s", "0\n");
    cinder_harness_run();
    char st[16] = {0};
    cinder_harness_fs_read("/sys/power/state", st, sizeof st);
    check(std::strncmp(st, "mem", 3) != 0, "0 in /contents/cinder_suspend_s keeps the SoC out of early suspend");
}

// The CPU helper: kernel-default scheduler slices once, max 1040 MHz while the screen is dark (jack or
// Bluetooth), restored when Power lights it. The opt-out file stops sched and cap outright.
static const char* kSched = "system:/system/vendor/cinder/bin/cinder-power sched";
static const char* kCap   = "system:/system/vendor/cinder/bin/cinder-power cap";
static const char* kUncap = "system:/system/vendor/cinder/bin/cinder-power uncap";

static void s_cpu_cap_follows_screen(void) {
    healthy_device();
    cinder_harness_script("cinder_get_screen_off_s", 30);
    cinder_harness_input_enable();
    cinder_harness_script("cinder_input", 10 /* CINDER_ACT_SLEEP: Power toggles the screen */);
    cinder_harness_key_at(50000, 116, 1);
    cinder_harness_key_at(50200, 116, 0);
    cinder_harness_set_budget_ms(100000);
    cinder_harness_run();
    check_eq(cinder_harness_count(kSched), 1, "scheduler slices set once per boot");
    check_eq(cinder_harness_count_between(kCap, 0, 50000), 1, "screen went dark -> one cap");
    check(cinder_harness_first_ms(kCap) > 29000, "…after the idle blank, not before");
    check_eq(cinder_harness_count(kUncap), 1, "Power lit the screen -> one uncap");
    check(cinder_harness_first_ms(kUncap) >= 50000, "…after the press, not before");
    check(cinder_harness_count_between(kCap, 51000, 100000) == 1, "dark again after 30 s idle -> capped again");
}

static void s_cpu_tune_off_by_file(void) {
    healthy_device();
    cinder_harness_script("cinder_get_screen_off_s", 30);
    cinder_harness_fs_write("/contents/cinder_no_cpu_tune", "");
    cinder_harness_set_budget_ms(100000);
    cinder_harness_run();
    check_eq(cinder_harness_count(kSched), 0, "cinder_no_cpu_tune: scheduler left alone");
    check_eq(cinder_harness_count(kCap), 0, "cinder_no_cpu_tune: clock never capped");
}

// ── blanking the panel must reach the SERVICE, not just the sysfs node ───────────────────────
//
// THE BUG. `set_backlight` has carried this comment since 2026-08-19: "measured with the node at 0,
// the service at 2 and the panel STILL LIT — the reported 'backlight off still powers the
// backlight'". It handles that itself (level 0 -> display_backlight(0)). But the two paths that
// actually blank the screen never went through it: `screen_auto_off` (idle timeout) and
// `screen_toggle`'s off-branch both did a raw fputc('0') to the node and stopped. So both of them
// "turned the screen off" by writing a number the service overrides, and the panel stayed lit.
//
// It went unnoticed for two weeks because the observable half worked. Anything watching the sysfs
// node — including this harness before it grew a DisplayService fake — saw "0" and called it a
// pass. These scenarios assert on the half that was missing.
//
// Both paths are covered separately on purpose: they are different callers of the same rule, and
// fixing one and not the other is precisely the state the code was in.
static void s_idle_blank_darkens_the_panel(void) {
    healthy_device();
    cinder_harness_script("cinder_get_screen_off_s", 30);   // blank after 30s idle
    cinder_harness_set_budget_ms(120000);
    cinder_harness_run();

    check(cinder_harness_count("log") >= 0, "");   // keep the trace alive for the dump below
    check_eq(cinder_harness_display_backlight(), 0,
             "the idle blank tells DisplayService to turn the panel off, not just the sysfs node");
    // …and the node too. Both halves, or the restore path has nothing to put back.
    char buf[32] = {0};
    if (cinder_harness_fs_read("/sys/class/leds/lcd-backlight/brightness", buf, sizeof buf) > 0)
        check(buf[0] == '0', "and still writes the brightness node");
}

// An idle blank leaves touch awake so a touch can wake it; left alone for five minutes it becomes a
// Power blank (touch asleep, only Power wakes it), so a pocket cannot keep lighting the panel.
static void s_idle_blank_locks_after_five_minutes(void) {
    healthy_device();
    cinder_harness_script("cinder_get_screen_off_s", 30);
    cinder_harness_set_budget_ms(600000);
    cinder_harness_run();

    const char* tv = "display:SetTouchPanelValidate";
    int n = cinder_harness_count(tv);
    check(n >= 1, "the touch panel is switched at all");
    check_eq(cinder_harness_arg(tv, n - 1), 0, "and the last word is 'asleep'");
    long long at = cinder_harness_last_ms(tv);
    std::printf("  .... locked at %lldms (30 s blank + 5 min)\n", at);
    check_range(at, 329000, 336000, "five minutes after the blank, not before");
    check_eq(cinder_harness_count_between(tv, 31000, 328000), 0,
             "touch stays awake for the five minutes in between");
    check_eq(cinder_harness_display_backlight(), 0, "still dark");
}

// Settings ▸ Bluetooth auto off: ten minutes dark and silent, and the radio goes off by the same
// path a tap on the switch takes. The second half is the switch off: nothing happens.
static void s_bt_idle_off(void) {
    healthy_device();
    cinder_harness_bt_set_radio(1);
    cinder_harness_script("cinder_get_bt_on", 1);
    cinder_harness_script("cinder_get_bt_idle_off", 1);
    cinder_harness_script("cinder_get_screen_off_s", 30);
    cinder_harness_set_budget_ms(900000);
    cinder_harness_run();
    // The boot reconcile also calls cinder_set_bt_on (with what the radio says); the LAST call is ours.
    const int n = cinder_harness_count("cinder_set_bt_on");
    long long at = cinder_harness_last_ms("cinder_set_bt_on");
    std::printf("  .... radio switched off at %lldms (30 s blank + 10 min)\n", at);
    check_range(at, 628000, 640000, "ten minutes after the screen went dark");
    check_eq(n > 0 ? cinder_harness_arg("cinder_set_bt_on", n - 1) : -1, 0, "and it was switched OFF");
}
static void s_bt_idle_off_default(void) {
    healthy_device();
    cinder_harness_bt_set_radio(1);
    cinder_harness_script("cinder_get_bt_on", 1);
    cinder_harness_script("cinder_get_bt_idle_off", 0);
    cinder_harness_script("cinder_get_screen_off_s", 30);
    cinder_harness_set_budget_ms(900000);
    cinder_harness_run();
    int offs = 0;
    for (int i = 0; i < cinder_harness_count("cinder_set_bt_on"); ++i)
        if (cinder_harness_arg("cinder_set_bt_on", i) == 0) ++offs;
    check_eq(offs, 0, "left alone unless the switch is on");
}

// The restore has to put back what was there, and that is an ORDERING rule:
// `display_backlight_remember()` caches the service's own level, and it only works while that
// level is still non-zero. Blank first and it caches 0 — the device then "restores" to 0 and wakes
// to a black screen with the backlight node reading normal, which is indistinguishable from dead.
// panel_dark() therefore remembers BEFORE it writes, and this is that rule stated as a test.
//
// Deliberately input-free. The obvious version of this drives the Power button and then a wake tap,
// and two attempts at it asserted nothing: synthetic key events land before the app is consuming
// its input nodes, so the scenario passed through a device that never saw the press. An ordering
// assertion over the trace needs no input at all and cannot fail that way. The Power-button path is
// not separately covered because it is the same function — screen_toggle() and screen_auto_off()
// both call panel_dark(), which is precisely the change that fixed them; they had the defect twice
// because they each carried their own copy of those four lines.
static void s_blank_remembers_before_zeroing(void) {
    healthy_device();
    cinder_harness_script("cinder_get_screen_off_s", 30);
    cinder_harness_set_budget_ms(120000);
    cinder_harness_run();

    check_eq(cinder_harness_before("display:GetLCDBacklightBrightness",
                                   "display:SetLCDBacklightBrightness"), 1,
             "the service level is READ before it is ever written (else the restore caches 0)");
    check(cinder_harness_count("display:SetLCDBacklightBrightness") >= 1,
          "and the service is actually driven");
    check_eq(cinder_harness_display_backlight(), 0, "ending dark, after the idle blank");
}

// ── repeat-all: the queue boundary, and the three things that look like it ───────────────────
// PlayerService has no loop-the-queue primitive, so main.cpp watches for the shape a queue end
// makes: the position pinned at the duration with `playing` gone 1 -> 0. That shape is NOT unique
// to a queue end, and until this scenario existed nothing off-device could reach the code at all —
// the generated stub for `cinder_audio_position` left its out-parameters untouched, so `tot > 0`
// was false in every scenario and the whole branch was unreachable (see harness.cpp).
//
// Two things are asserted here, and both are defects this scenario was written for:
//   * a lap is built from CINDER'S CONTEXT (`cinder_repeat_all_prepare` -> the pending-play
//     channel), not from the URI list the shim last issued. A queue flush hands the shim
//     `[current] + queue + context[idx+1..]`, so replaying THAT loops only the tail: swipe-queue
//     one song at track 5 of an album and tracks 1-4 never play again.
//   * and it only fires on the LAST track of the sequence.
static void s_repeat_all(void) {
    healthy_device();
    cinder_harness_script("cinder_get_repeat_all", 1);
    cinder_harness_script("cinder_audio_is_playing", 0);   // the service says it has stopped
    cinder_harness_script("cinder_on_last_track", 1);      // …at the end of the sequence
    cinder_harness_script("cinder_repeat_all_prepare", 1);
    cinder_harness_script("cinder_pending_play_count", 3);  // a three-track context to lap
    cinder_harness_play_position(304173, 304173);          // pinned at the duration (3f, measured)
    cinder_harness_set_budget_ms(60000);
    cinder_harness_run();

    check(cinder_harness_count("cinder_repeat_all_prepare") >= 1,
          "the lap is built from Cinder's own context");
    // …and goes down the ordinary pending-play channel: play_pending_sequence drains the URIs.
    // (The URIs themselves come back empty here — the generated stub cannot fill a char buffer —
    // so the assertion is that the channel was DRAINED, which only that path does.)
    check(cinder_harness_count("cinder_pending_play_uri") >= 3,
          "…and handed to PlayerService through the pending-play channel");
    check_eq(cinder_harness_count("cinder_audio_restart_sequence"), 0,
             "not the shim's last URI list, which after a queue flush is only the tail");
    // The latch: without it this fires every frame for as long as the player sits at the end.
    int laps = cinder_harness_count("cinder_repeat_all_prepare");
    std::printf("  .... %d lap(s) over 60s parked at the end of the queue\n", laps);
    check_range(laps, 1, 2, "the end of a queue is one lap, not one per frame");
}

// The same shape, in the middle of the sequence — which is what a PAUSE inside the last second and
// a half of ANY track looks like. It must not restart the queue: the report this guards against is
// "it jumped back to track 1 on its own".
static void s_repeat_all_midtrack(void) {
    healthy_device();
    cinder_harness_script("cinder_get_repeat_all", 1);
    cinder_harness_script("cinder_audio_is_playing", 0);
    cinder_harness_script("cinder_on_last_track", 0);      // track 3 of 12, not the last
    cinder_harness_script("cinder_repeat_all_prepare", 1);
    cinder_harness_play_position(303500, 304173);          // 673 ms from the end, paused
    cinder_harness_set_budget_ms(60000);
    cinder_harness_run();

    check_eq(cinder_harness_count("cinder_repeat_all_prepare"), 0,
             "a pause near the end of a middle track is not the end of the queue");
    check_eq(cinder_harness_count("cinder_audio_restart_sequence"), 0,
             "and nothing restarted the sequence by the old path either");
}

// And with repeat-all OFF, the end of a queue is just the end of a queue.
static void s_repeat_all_off(void) {
    healthy_device();
    cinder_harness_script("cinder_get_repeat_all", 0);
    cinder_harness_script("cinder_audio_is_playing", 0);
    cinder_harness_script("cinder_on_last_track", 1);
    cinder_harness_script("cinder_repeat_all_prepare", 1);
    cinder_harness_play_position(304173, 304173);
    cinder_harness_set_budget_ms(60000);
    cinder_harness_run();

    check_eq(cinder_harness_count("cinder_repeat_all_prepare"), 0, "nothing loops with repeat off");
    check_eq(cinder_harness_count("cinder_audio_play_tracks"), 0, "and nothing starts playing");
}

// ── ◁ from history keeps a pause ──────────────────────────────────────────────────────────────
// Paused at the start of a song, ◁ handed the previous one over and started it (12-20), where ▷
// stays paused. Now it is loaded paused, and the resume armed at the start is spent with it.
static void prev_fixture(long long playing) {
    healthy_device();
    cinder_harness_input_enable();
    cinder_harness_script("cinder_audio_is_playing", playing);
    cinder_harness_play_position(1000, 200000);
    cinder_harness_script("cinder_tap", 3 /* CINDER_ACT_PREV */);
    cinder_harness_script("cinder_prepare_previous_play", 1);
    cinder_harness_script("cinder_pending_play_count", 3);
    cinder_harness_script("cinder_pending_play_uri", 5);
    cinder_harness_tap_at(30000, 240, 400);
    cinder_harness_set_budget_ms(40000);
    cinder_harness_run();
}
static void s_prev_paused(void) {
    prev_fixture(0);
    check_eq(cinder_harness_count("cinder_audio_load_tracks"), 1, "paused: the previous song is loaded");
    check_eq(cinder_harness_count("cinder_audio_play_tracks"), 0, "…and not started");
    check(cinder_harness_count_between("cinder_resume_cancel", 29000, 40000) == 1, "the start's resume is spent");
}
static void s_prev_playing(void) {
    prev_fixture(1);
    check_eq(cinder_harness_count("cinder_audio_play_tracks"), 1, "playing: the previous song plays");
    check_eq(cinder_harness_count("cinder_audio_load_tracks"), 0, "…as before");
}

// ── an audiobook starts where the listener left it ─────────────────────────────────────────────
// Playing a book queues its chapters from the saved one and leaves an offset for the shell to seek
// to (`cinder_take_play_seek_ms`). Three things are asserted: the offset is applied once the
// sequence is playing; nothing is seeked for anything else (an offset of 0 — music, a book not
// started); and a play that failed to start does not seek whatever is left of the old one.
// (The URI strings come back empty from the generated stub, so a URI "length" is scripted instead.)
static void book_play_fixture(long long seek_ms, long long play_rc) {
    healthy_device();
    cinder_harness_input_enable();
    cinder_harness_script("cinder_tap", 8 /* CINDER_ACT_PLAY_INDEX */);
    cinder_harness_script("cinder_pending_play_count", 3);
    cinder_harness_script("cinder_pending_play_start", 1);
    cinder_harness_script("cinder_pending_play_uri", 5);
    cinder_harness_script("cinder_audio_play_tracks", play_rc);
    cinder_harness_script("cinder_take_play_seek_ms", seek_ms);
    cinder_harness_tap_at(20000, 240, 400);
    cinder_harness_set_budget_ms(30000);
    cinder_harness_run();
}

// FM mixes with the player, so a song picked over it needs FM off first; Now Playing then goes back
// from the radio to the library.
static void s_fm_off_for_a_song(void) {
    healthy_device();
    cinder_harness_input_enable();
    const long long taps[] = {40 /* CINDER_ACT_FM_POWER */, 8 /* CINDER_ACT_PLAY_INDEX */};
    cinder_harness_script_seq("cinder_tap", taps, 2);
    cinder_harness_script("cinder_fm_playing", 1);
    cinder_harness_script("cinder_pending_play_count", 3);
    cinder_harness_script("cinder_pending_play_uri", 5);
    cinder_harness_tap_at(20000, 240, 400);
    cinder_harness_tap_at(30000, 240, 400);
    cinder_harness_set_budget_ms(40000);
    cinder_harness_run();
    check_eq(cinder_harness_count("cinder_tuner_start"), 1, "FM came on");
    check_eq(cinder_harness_count("cinder_audio_play_tracks"), 1, "then a song was picked");
    check(cinder_harness_last_before("cinder_tuner_stop", "cinder_audio_play_tracks") == 1,
          "and FM went off before it started");
    check(cinder_harness_last_before("cinder_resume_rearm", "cinder_resume_cancel") == 1,
          "the resume FM's end arms does not outlive the pick");
    int on = -1, off = -1;
    for (int i = 0; i < cinder_harness_count("cinder_set_live_source"); ++i) {
        const long long k = cinder_harness_arg("cinder_set_live_source", i);
        if (k == 4 && on < 0) on = i;
        if (k == 0) off = i;
    }
    check(on >= 0 && off > on, "Now Playing was told FM, then the library again");
}

static void s_book_seek(void) {
    book_play_fixture(754000, 0);
    check_eq(cinder_harness_count("cinder_audio_play_tracks"), 1, "the book's chapters were handed over");
    check_eq(cinder_harness_count("cinder_audio_seek_ms"), 1, "and the saved place was sought to");
    check_eq(cinder_harness_arg("cinder_audio_seek_ms", 0), 754000, "…12:34 into the chapter");
    check_eq(cinder_harness_count("cinder_notify_seek_ms"), 1, "the progress bar was told");
}

static void s_book_no_seek_for_music(void) {
    book_play_fixture(0, 0);
    check_eq(cinder_harness_count("cinder_audio_play_tracks"), 1, "the tapped track played");
    check_eq(cinder_harness_count("cinder_audio_seek_ms"), 0, "and nothing was sought to");
}

static void s_book_no_seek_when_play_failed(void) {
    book_play_fixture(754000, -1);
    check_eq(cinder_harness_count("cinder_audio_play_tracks"), 1, "the shell tried to play");
    check_eq(cinder_harness_count("cinder_audio_seek_ms"), 0, "a play that failed seeks nothing");
    check_eq(cinder_harness_count("cinder_take_play_seek_ms"), 1, "yet the offset was still taken, so it cannot leak");
}

// The same for the first ▶ after a boot. With the player's thread the start has only been handed
// over when the seek is asked for.
static void s_resume_no_seek_when_play_failed(void) {
    healthy_device();
    cinder_harness_input_enable();
    cinder_harness_script("cinder_tap", 1 /* CINDER_ACT_PLAYPAUSE */);
    cinder_harness_script("cinder_resume_load", 1);
    cinder_harness_script("cinder_resume_take_pending", 1);
    cinder_harness_script("cinder_pending_play_count", 3);
    cinder_harness_script("cinder_pending_play_uri", 5);
    cinder_harness_script("cinder_play_position_ms", 98000);
    cinder_harness_script("cinder_audio_play_tracks", -1);
    cinder_harness_tap_at(20000, 240, 400);
    cinder_harness_set_budget_ms(30000);
    cinder_harness_run();
    check_eq(cinder_harness_count("cinder_audio_play_tracks"), 1, "the saved list was handed over");
    check_eq(cinder_harness_count("cinder_audio_seek_ms"), 0, "a play that failed seeks nothing");
}

// ── the first ▶ after a boot starts at the saved place ────────────────────────────────────────
// PlayerService is on no song then. The in-place rule ("another song at the front starts from
// zero") took the saved offset with it, and every resume began at 0:00 (found 2026-12-01).
static void s_resume_seek(void) {
    healthy_device();
    cinder_harness_input_enable();
    cinder_harness_script("cinder_tap", 1 /* CINDER_ACT_PLAYPAUSE */);
    cinder_harness_script("cinder_resume_load", 1);
    cinder_harness_script("cinder_resume_take_pending", 1);
    cinder_harness_script("cinder_pending_play_count", 3);
    cinder_harness_script("cinder_pending_play_uri", 5);
    cinder_harness_script("cinder_play_position_ms", 98000);
    cinder_harness_tap_at(20000, 240, 400);
    cinder_harness_set_budget_ms(30000);
    cinder_harness_run();
    check_eq(cinder_harness_count("cinder_audio_play_tracks"), 1, "the saved list was handed over");
    check_eq(cinder_harness_count("cinder_audio_seek_ms"), 1, "and the saved place was sought to");
    check_eq(cinder_harness_arg("cinder_audio_seek_ms", 0), 98000, "…1:38");
}

// ── stop after this song (Sleep ▸ End of song) ──────────────────────────────────────────────────
// PlayerService has no "stop at the end of this track", and the position arrives ~1x/s, so
// main.cpp's stop_after_tick() EXTRAPOLATES it between callbacks and pauses STOP_AFTER_LEAD_MS
// before the end. Three things are asserted: it pauses once near the end and hands the setting
// back (`cinder_stop_after_done`); a position that stops arriving mid-song cannot run the estimate
// on to the end (the 1.5 s cap); and a song that is not playing is never paused by it.
static void s_stop_after(void) {
    healthy_device();
    cinder_harness_script("cinder_get_stop_after", 1);
    cinder_harness_script("cinder_audio_is_playing", 1);
    cinder_harness_play_position(303900, 304000);           // 100 ms from the end, playing
    cinder_harness_set_budget_ms(20000);
    cinder_harness_run();

    check(cinder_harness_count("cinder_stop_after_done") >= 1, "the end of the song disarms it");
    check_eq(cinder_harness_count("cinder_audio_pause"), 1, "and pauses exactly once");
    check_eq(cinder_harness_count("cinder_audio_seek_ms"), 0, "…without touching the position");
}

static void s_stop_after_midsong(void) {
    healthy_device();
    cinder_harness_script("cinder_get_stop_after", 1);
    cinder_harness_script("cinder_audio_is_playing", 1);
    cinder_harness_play_position(100000, 304000);           // the callbacks stopped at 1:40
    cinder_harness_set_budget_ms(20000);
    cinder_harness_run();

    check_eq(cinder_harness_count("cinder_stop_after_done"), 0,
             "a position that stopped arriving is extrapolated 1.5 s at most, not to the end");
    check_eq(cinder_harness_count("cinder_audio_pause"), 0, "so nothing is paused mid-song");
}

static void s_stop_after_paused(void) {
    healthy_device();
    cinder_harness_script("cinder_get_stop_after", 1);
    cinder_harness_script("cinder_audio_is_playing", 0);    // already paused, near the end
    cinder_harness_play_position(303900, 304000);
    cinder_harness_set_budget_ms(20000);
    cinder_harness_run();

    check_eq(cinder_harness_count("cinder_stop_after_done"), 0, "a paused song is not ending");
    check_eq(cinder_harness_count("cinder_audio_pause"), 0, "and is not paused again");
}

// ── the wall clock steps BACKWARDS after the first frame ─────────────────────────────────────
// A date set by hand, or the 32-bit time_t wrap on 2038-01-19 that lands the device in 1901. The
// bad-boot health check is "still alive 8 s after first paint", and it used to measure that with
// time(): after a backward step `now - first_paint` is hugely negative, never reaches 8, the counter
// is never cleared — and two such boots latch the device into stock. A duration is a monotonic
// question.
static void s_clock_steps_back(void) {
    healthy_device();
    cinder_harness_fs_write("/data/cinder/bootcount", "1");
    cinder_harness_state_set_at(3000, "wall_offset_s", -4294967296LL);   // 2^32 s back: the wrap
    cinder_harness_set_budget_ms(20000);
    cinder_harness_run();
    check(cinder_harness_first_ms("cinder_render_tick") < 3000, "the step lands after the first frame");
    char buf[8] = {0};
    cinder_harness_fs_read("/data/cinder/bootcount", buf, sizeof buf);
    check(buf[0] == '0', "the bad-boot counter is still cleared after the clock went back");
}

// ── the codec on Bluetooth, with the screen lit ───────────────────────────────────────────────────
// Standby used to wait for a dark screen whatever the route, and woke the codec again on every
// wake: nine standbys in twenty minutes of one walk, the amplifier driving an empty jack for most
// of them. On Bluetooth the codec is not in the path, lit screen or not. On the jack it is, and a
// lit screen still keeps it awake.
static int codec_standbys(void) {
    int n = 0;
    for (int i = 0; i < cinder_harness_count("cinder_codec_set_standby"); ++i)
        if (cinder_harness_arg("cinder_codec_set_standby", i) == 1) ++n;
    return n;
}
static void s_codec_bt_lit(void) {
    healthy_device();
    cinder_harness_script("cinder_get_screen_off_s", 0);     // the screen never blanks
    cinder_harness_script("cinder_get_bt_route", 1);
    cinder_harness_script("cinder_audio_is_playing", 1);     // library music, over the link
    cinder_harness_set_budget_ms(90000);
    cinder_harness_run();
    check_eq(codec_standbys(), 1, "playing over Bluetooth with the screen on: the codec goes to standby, once");
    long long at = cinder_harness_first_ms("cinder_codec_set_standby");
    // Seconds, not thirty: stage 1 begins 5 s into a dark screen and the driver ignores standby
    // during it, so a later standby never landed (11-10).
    check_range(at, 1000, 27999, "…within a few seconds, not thirty");
}
static void s_codec_jack_lit(void) {
    healthy_device();
    cinder_harness_script("cinder_get_screen_off_s", 0);
    cinder_harness_script("cinder_get_bt_route", 0);
    cinder_harness_script("cinder_audio_is_playing", 0);
    cinder_harness_set_budget_ms(90000);
    cinder_harness_run();
    check_eq(codec_standbys(), 0, "on the jack a lit screen keeps the codec awake, as before");
}

// A plug going in (12-21, 727 ms on the owner's player): the driver reports it, then keeps its lock while
// it sets the amp up for the new plug, and a read of the plug type waits for all of that. The screen must
// keep moving meanwhile, and the volume must still be put right once the driver is done.
static void s_jack_plug_lit(void) {
    healthy_device();
    cinder_harness_script("cinder_get_screen_off_s", 0);
    cinder_harness_script("cinder_get_volume", 40);
    cinder_harness_script("cinder_codec_get_master_volume", 63);   // Sony's own idea of the level
    cinder_harness_script("cinder_codec_get_jack_se", 1);
    cinder_harness_script_delay("cinder_codec_get_jack_se", 700);
    cinder_harness_script_delay("cinder_codec_get_master_volume", 700);   // the same lock
    cinder_harness_fs_write("/sys/class/switch/cxd3778gf_h2w/state", "0\n");
    cinder_harness_fs_write_at(30000, "/sys/class/switch/cxd3778gf_h2w/state", "1\n");
    cinder_harness_set_budget_ms(40000);
    cinder_harness_run();
    int still = 0;   // tenths of a second with no frame at all
    for (long long t = 29000; t < 36000; t += 100)
        if (cinder_harness_count_between("cinder_render_tick", t, t + 99) == 0) ++still;
    check_eq(still, 0, "the screen keeps moving while the driver sets the plug up");
    long long fixed = 30000;   // when the level went out again
    while (fixed < 36000 && cinder_harness_count_between("cinder_codec_set_master_volume", 30000, fixed) == 0) ++fixed;
    // The edge is seen within a second of the plug, and the driver holds its lock for 700 ms after that.
    check_range(fixed, 30700, 32000, "the level Sony put back is corrected as soon as the driver is done");
}

// Power pressed as the player falls asleep (12-22, 1.2 s of still screen): the driver sets the codec up again
// after the panel is lit and keeps its lock meanwhile, and the volume check after a wake waited for it.
static void s_wake_codec_busy(void) {
    healthy_device();
    cinder_harness_input_enable();
    cinder_harness_script("cinder_get_screen_off_s", 0);
    cinder_harness_script("cinder_get_volume", 40);
    cinder_harness_script("cinder_codec_get_master_volume", 63);   // drifted while it slept
    cinder_harness_script_delay("cinder_codec_get_master_volume", 900);
    cinder_harness_script_delay("display:SetTouchPanelValidate", 300);   // the touch chip's power-up
    cinder_harness_script("cinder_input", 10 /* SLEEP: what the UI answers to Power */);
    cinder_harness_key_at(20000, 116, 1);
    cinder_harness_key_at(20100, 116, 0);
    cinder_harness_key_at(30000, 116, 1);
    cinder_harness_key_at(30100, 116, 0);
    cinder_harness_set_budget_ms(40000);
    cinder_harness_run();
    const long long lit = cinder_harness_last_ms("display:SetTouchPanelValidate");   // the dark loop looks once a second here
    int still = 0;   // tenths of a second with no frame at all
    for (long long t = lit; t < lit + 1500; t += 100)
        if (cinder_harness_count_between("cinder_render_tick", t, t + 99) == 0) ++still;
    check_eq(still, 0, "the screen moves while the driver wakes the codec and the touch panel");
    check_range(cinder_harness_count_between("cinder_codec_set_master_volume", lit + 800, lit + 1100), 1, 3,
                "the level is put right as soon as the driver is done");
}

// The standby is written on its own thread now (codec_standby.h, a 0.3 s write that froze the screen,
// 12-20), so the tick learns of a refusal one write later. It must still ask again, and not stop asking.
static void s_codec_refused(void) {
    healthy_device();
    cinder_harness_script("cinder_get_screen_off_s", 0);
    cinder_harness_script("cinder_get_bt_route", 1);
    cinder_harness_script("cinder_audio_is_playing", 1);
    cinder_harness_script("cinder_codec_set_standby", -5);   // the driver says no, every time
    cinder_harness_set_budget_ms(30000);
    cinder_harness_run();
    check_range(codec_standbys(), 10, 30, "a refused standby is asked again about once a second");
}

// ── PAUSE from the headphones ─────────────────────────────────────────────────────────────────────
// AVRCP has a discrete PAUSE (evdev 201) and STOP (166) beside PLAY (200), and headphones that
// track the player's state send PAUSE while it is playing. Only PLAY was mapped: six PAUSE presses
// in the owner's log did nothing. They reach the play/pause button now, and only to pause.
static int play_presses(long long from, long long to) {
    // Nothing else is pressed in these windows, so every button press in one is the key under test;
    // that it arrived as the play/pause button is checked once, over the whole run.
    return cinder_harness_count_between("cinder_input", from, to);
}
static bool only_play_button(void) {
    for (int i = 0; i < cinder_harness_count("cinder_input"); ++i)
        if (cinder_harness_arg("cinder_input", i) != 7 /* CINDER_BTN_PLAY */) return false;
    return true;
}
static void s_pause_key_playing(void) {
    healthy_device();
    cinder_harness_input_enable();
    cinder_harness_script("cinder_audio_is_playing", 1);
    cinder_harness_key_at(30000, 201, 1); cinder_harness_key_at(30200, 201, 0);
    cinder_harness_key_at(34000, 166, 1); cinder_harness_key_at(34200, 166, 0);
    cinder_harness_set_budget_ms(40000);
    cinder_harness_run();
    check_eq(play_presses(29000, 33000), 1, "PAUSE while playing reaches the play/pause button");
    check_eq(play_presses(33000, 40000), 1, "…and so does STOP");
    check(only_play_button(), "both arrive as the play/pause button");
}
static void s_pause_key_paused(void) {
    healthy_device();
    cinder_harness_input_enable();
    cinder_harness_script("cinder_audio_is_playing", 0);
    cinder_harness_key_at(30000, 201, 1); cinder_harness_key_at(30200, 201, 0);
    cinder_harness_key_at(34000, 200, 1); cinder_harness_key_at(34200, 200, 0);
    cinder_harness_set_budget_ms(40000);
    cinder_harness_run();
    check_eq(play_presses(29000, 33000), 0, "PAUSE while nothing is playing does not start it");
    check_eq(play_presses(33000, 40000), 1, "PLAY still does");
}

// ── proof for the hagodaemon wrapper's trial (deploy/cinder-guard.sh) ─────────────────────────────
// The boot guard takes the wrapper away unless the last boot left these files. Sony's binary kept
// beside the wrapper is how the app knows the player has one.
static bool there(const char* path) { char b[4]; return cinder_harness_fs_read(path, b, sizeof b) >= 0; }
static void s_wrapper_proof(void) {
    healthy_device();
    cinder_harness_fs_write("/system/vendor/sony/bin/hagodaemon.real", "sony");
    cinder_harness_script("cinder_audio_is_playing", 1);
    cinder_harness_set_budget_ms(30000);
    cinder_harness_run();
    check(there("/data/cinder/hago_up"), "a healthy boot leaves hago_up");
    check(there("/data/cinder/hago_ok"), "five seconds of audio leaves hago_ok");
    check(!there("/data/cinder/hago_play"), "…and no playback is left outstanding");
}
static void s_wrapper_proof_silent(void) {
    healthy_device();
    cinder_harness_fs_write("/system/vendor/sony/bin/hagodaemon.real", "sony");
    cinder_harness_script("cinder_audio_is_playing", 0);
    cinder_harness_set_budget_ms(30000);
    cinder_harness_run();
    check(there("/data/cinder/hago_up"), "a healthy boot that plays nothing still leaves hago_up");
    check(!there("/data/cinder/hago_ok"), "…but nothing says audio ran");
}
static void s_wrapper_proof_none(void) {
    healthy_device();
    cinder_harness_script("cinder_audio_is_playing", 1);
    cinder_harness_set_budget_ms(30000);
    cinder_harness_run();
    check(!there("/data/cinder/hago_up") && !there("/data/cinder/hago_ok"),
          "no wrapper on the player: no proof files are written");
}

// The real shell starts a one-URI preview, waits for the matching URI, seeks to the plan, counts
// only playing time, advances exactly once per finite candidate and pauses at the end.
static void s_zappin_preview(void) {
    healthy_device();
    cinder_harness_input_enable();
    cinder_harness_script("cinder_tap", 52); // CINDER_ACT_ZAPPIN_START from the real input drain
    cinder_harness_script("cinder_zappin_generation", 7);
    cinder_harness_script("cinder_zappin_candidate_count", 2);
    cinder_harness_script("cinder_zappin_current_index", 0);
    cinder_harness_script("cinder_zappin_confirm_candidate", 1);
    static const long long source_accepted[] = {1, 1};
    cinder_harness_script_seq("cinder_zappin_set_source", source_accepted, 2);
    cinder_harness_script("cinder_audio_is_playing", 1);
    static const long long advances[] = {1, -1};
    cinder_harness_script_seq("cinder_zappin_advance", advances, 2);
    cinder_harness_play_position(62000, 180000);
    cinder_harness_tap_at(20000, 240, 400);
    cinder_harness_set_budget_ms(31000);
    cinder_harness_run();

    check_eq(cinder_harness_count("cinder_audio_play_tracks"), 2,
             "two candidate URIs were handed to PlayerService");
    check_eq(cinder_harness_count("cinder_zappin_confirm_candidate"), 2,
             "each seek waited for its URI and session confirmation");
    check_eq(cinder_harness_count("cinder_zappin_set_source"), 2,
             "the menu source label updates only after the candidate is confirmed");
    check_eq(cinder_harness_count("cinder_toast_key"), 0,
             "source labels update without repeated toasts over the preview controls");
    check_eq(cinder_harness_arg("cinder_zappin_set_source", 0), 1,
             "first candidate reports SABI source");
    check_eq(cinder_harness_arg("cinder_zappin_set_source", 1), 2,
             "second candidate reports fixed fallback source");
    check_eq(cinder_harness_count("cinder_audio_seek_ms"), 2,
             "one bounded seek per candidate");
    check_eq(cinder_harness_arg("cinder_audio_seek_ms", 0), 62000,
             "valid SABI start was used for the first candidate");
    check_eq(cinder_harness_arg("cinder_audio_seek_ms", 1), 45000,
             "fixed fallback start was used for the second candidate");
    check_eq(cinder_harness_count("cinder_zappin_end"), 1,
             "the finite pass explicitly ends at the last candidate");
    check_eq(cinder_harness_before("cinder_audio_current_uri", "cinder_audio_seek_ms"), 1,
             "the shell checks the live URI before seeking");
    check_eq(cinder_harness_count("cinder_audio_pause"), 1,
             "the last preview is paused instead of playing the song in full");
}

// A URI can be confirmed while the seek itself is refused. The candidate must not be reported as
// active; the shell should consume it once and continue its bounded pass.
static void s_zappin_seek_failure_skips_candidate(void) {
    healthy_device();
    cinder_harness_input_enable();
    cinder_harness_script("cinder_tap", 52);
    cinder_harness_script("cinder_zappin_generation", 7);
    cinder_harness_script("cinder_zappin_candidate_count", 2);
    cinder_harness_script("cinder_zappin_current_index", 0);
    cinder_harness_script("cinder_zappin_confirm_candidate", 1);
    static const long long seek_results[] = {-1, 0};
    cinder_harness_script_seq("cinder_audio_seek_ms", seek_results, 2);
    cinder_harness_script("cinder_zappin_set_source", 1);
    cinder_harness_script("cinder_audio_is_playing", 1);
    static const long long advances[] = {1, -1};
    cinder_harness_script_seq("cinder_zappin_advance", advances, 2);
    cinder_harness_play_position(62000, 180000);
    cinder_harness_tap_at(20000, 240, 400);
    cinder_harness_set_budget_ms(31000);
    cinder_harness_run();

    check_eq(cinder_harness_count("cinder_audio_play_tracks"), 2,
             "the rejected seek advances to the next candidate exactly once");
    check_eq(cinder_harness_count("cinder_audio_seek_ms"), 2,
             "the second candidate receives its own seek attempt");
    check_eq(cinder_harness_arg("cinder_audio_seek_ms", 0), 62000,
             "the first candidate's planned seek was injected as rejected");
    check_eq(cinder_harness_count("cinder_zappin_set_source"), 1,
             "a failed candidate never updates the visible source");
    check_eq(cinder_harness_count("cinder_zappin_end"), 1,
             "the finite pass still ends after the remaining candidate");
    check(zappin_seek_was_sent(0, 0), "only a successful guard and seek permit preview activation");
    check(!zappin_seek_was_sent(-1, 0) && !zappin_seek_was_sent(0, -1),
          "either a recovered guard or controller refusal rejects the seek");
    check(!zappin_resume_after_confirmation(true),
          "a delayed URI confirmation cannot override the user's Pause");
    check(zappin_resume_after_confirmation(false),
          "confirmation resumes only when the user has not paused");
    check(!zappin_new_request_position_ready(false, 0)
          && !zappin_new_request_position_ready(true, 62000)
          && zappin_new_request_position_ready(true, 0),
          "a late same-URI snapshot is rejected until the new sequence reports its reset position");
}

static void zappin_shell_preview_setup(void) {
    healthy_device();
    cinder_harness_input_enable();
    cinder_harness_script("cinder_zappin_hold_active", 1); // the FFI holds persistence
    cinder_harness_script("cinder_zappin_generation", 7);
    cinder_harness_script("cinder_zappin_candidate_count", 2);
    cinder_harness_script("cinder_zappin_current_index", 0);
    cinder_harness_script("cinder_zappin_confirm_candidate", 1);
    cinder_harness_script("cinder_audio_is_playing", 1);
    cinder_harness_play_position(62000, 180000);
}

static void zappin_restore_checkpoint_case(int saved_ms, const char* first_uri) {
    const char* next_uri = std::strcmp(first_uri, "/music/first.flac") == 0
        ? "/music/second.flac" : "/music/third.flac";
    zappin_shell_preview_setup();
    cinder_harness_play_position_at(19000, 0, 180000);
    // The real FFI returns 1 on the first refusal notification. A successful in-place edit must
    // never call that mutating notification, even though the generic fake defaults to 0.
    cinder_harness_script("cinder_queue_edit_refused", 1);
    static const long long taps[] = {52, 53, 1};
    cinder_harness_script_seq("cinder_tap", taps, 3);
    cinder_harness_script("cinder_zappin_prepare_normal_queue", 1);
    cinder_harness_script("cinder_play_position_ms", saved_ms);
    cinder_harness_script("cinder_pending_play_count", 2);
    cinder_harness_script("cinder_pending_play_start", 0);
    cinder_harness_pending_play_uri_set(0, first_uri);
    cinder_harness_pending_play_uri_set(1, next_uri);
    cinder_harness_tap_at(20000, 240, 400);
    cinder_harness_tap_at(21500, 240, 400);
    cinder_harness_tap_at(23000, 240, 400);
    cinder_harness_set_budget_ms(25000);
    cinder_harness_run();

    char uri[128] = {};
    check_eq(cinder_harness_audio_queue_count(), 2,
             "Play after End restores the original multi-track queue");
    check(cinder_harness_audio_queue_uri(0, uri, sizeof uri) > 0
          && !std::strcmp(uri, first_uri), "restored queue keeps its first URI");
    check(cinder_harness_audio_queue_uri(1, uri, sizeof uri) > 0
          && !std::strcmp(uri, next_uri), "restored queue keeps its next URI");
    check_eq(cinder_harness_arg("cinder_audio_seek_ms", cinder_harness_count("cinder_audio_seek_ms") - 1),
             saved_ms, "Play after End seeks back to the old saved offset");
    if (std::strcmp(first_uri, "/music/first.flac") == 0) {
        check_eq(cinder_harness_count("cinder_audio_play"), 1,
                 "Play after End resumes the in-place restored sequence");
    } else {
        check_eq(cinder_harness_count("cinder_audio_play_tracks"), 2,
                 "a different restored URI is started through its new sequence");
    }
    check_eq(cinder_harness_count("cinder_queue_edit_refused"), 0,
             "a successful edit does not mark the real FFI queue as refused");
}

static void s_zappin_end_play_restores_queue_and_bookmark(void) {
    zappin_restore_checkpoint_case(12000, "/music/first.flac");
}
static void s_zappin_restore_zero_checkpoint(void) {
    zappin_restore_checkpoint_case(0, "/music/first.flac");
}
static void s_zappin_restore_different_uri_checkpoint(void) {
    zappin_restore_checkpoint_case(12000, "/music/second.flac");
}

static void s_zappin_end_next_restores_queue_before_transport(void) {
    zappin_shell_preview_setup();
    static const long long taps[] = {52, 53, 2}; // start, End, ordinary Next
    cinder_harness_script_seq("cinder_tap", taps, 3);
    cinder_harness_script("cinder_zappin_prepare_normal_queue", 1);
    cinder_harness_script("cinder_play_position_ms", 12000);
    cinder_harness_script("cinder_pending_play_count", 2);
    cinder_harness_script("cinder_pending_play_start", 0);
    cinder_harness_pending_play_uri_set(0, "/music/first.flac");
    cinder_harness_pending_play_uri_set(1, "/music/second.flac");
    cinder_harness_tap_at(20000, 240, 400);
    cinder_harness_tap_at(21500, 240, 400);
    cinder_harness_tap_at(23000, 240, 400);
    cinder_harness_set_budget_ms(25000);
    cinder_harness_run();

    char uri[128] = {};
    check_eq(cinder_harness_audio_queue_count(), 2,
             "End then Next restores the normal multi-track sequence");
    check(cinder_harness_audio_queue_uri(0, uri, sizeof uri) > 0
          && !std::strcmp(uri, "/music/first.flac"), "Next begins from the original queue head");
    check(cinder_harness_audio_queue_uri(1, uri, sizeof uri) > 0
          && !std::strcmp(uri, "/music/second.flac"), "Next retains the original following track");
    check_eq(cinder_harness_arg("cinder_audio_seek_ms", cinder_harness_count("cinder_audio_seek_ms") - 1),
             12000, "the old bookmark is restored before the transport step");
    check_eq(cinder_harness_count("cinder_audio_next_track"), 1,
             "Next is applied only after the normal queue is restored");
}

static void s_zappin_end_prev_restores_queue_before_transport(void) {
    zappin_shell_preview_setup();
    static const long long taps[] = {52, 53, 3}; // start, End, ordinary Prev
    cinder_harness_script_seq("cinder_tap", taps, 3);
    cinder_harness_script("cinder_zappin_prepare_normal_queue", 1);
    cinder_harness_script("cinder_play_position_ms", 12000);
    cinder_harness_script("cinder_pending_play_count", 2);
    cinder_harness_script("cinder_pending_play_start", 0);
    cinder_harness_pending_play_uri_set(0, "/music/first.flac");
    cinder_harness_pending_play_uri_set(1, "/music/second.flac");
    cinder_harness_tap_at(20000, 240, 400);
    cinder_harness_tap_at(21500, 240, 400);
    cinder_harness_tap_at(23000, 240, 400);
    cinder_harness_set_budget_ms(25000);
    cinder_harness_run();

    char uri[128] = {};
    check_eq(cinder_harness_audio_queue_count(), 2,
             "End then Prev restores the normal multi-track sequence");
    check(cinder_harness_audio_queue_uri(0, uri, sizeof uri) > 0
          && !std::strcmp(uri, "/music/first.flac"), "Prev operates on the original queue head");
    check(cinder_harness_audio_queue_uri(1, uri, sizeof uri) > 0
          && !std::strcmp(uri, "/music/second.flac"), "Prev retains the original following track");
    check_eq(cinder_harness_arg("cinder_audio_seek_ms", cinder_harness_count("cinder_audio_seek_ms") - 1),
             12000, "the old bookmark is restored before Prev is applied");
    check_eq(cinder_harness_count("cinder_audio_prev_track"), 1,
             "Prev is applied only after the normal queue is restored");
}

static void s_zappin_end_next_restore_failure_keeps_preview_held(void) {
    zappin_shell_preview_setup();
    static const long long taps[] = {52, 53, 2};
    cinder_harness_script_seq("cinder_tap", taps, 3);
    cinder_harness_script("cinder_zappin_prepare_normal_queue", 0);
    cinder_harness_tap_at(20000, 240, 400);
    cinder_harness_tap_at(21500, 240, 400);
    cinder_harness_tap_at(23000, 240, 400);
    cinder_harness_set_budget_ms(25000);
    cinder_harness_run();

    check_eq(cinder_harness_count("cinder_audio_play_tracks"), 1,
             "failed queue restoration does not submit a replacement sequence");
    check_eq(cinder_harness_count("cinder_audio_next_track"), 0,
             "failed queue restoration never sends Next to the one-URI preview");
    check_eq(cinder_harness_count("cinder_audio_pause"), 1,
             "the preview remains paused after restoration fails");
    check_eq(cinder_harness_count("cinder_toast_key"), 1,
             "the user receives a localized queue restoration failure message");
}

static void s_zappin_full_same_uri_waits_for_live_zero(void) {
    zappin_shell_preview_setup();
    static const long long taps[] = {52, 54};
    cinder_harness_script_seq("cinder_tap", taps, 2);
    cinder_harness_script("cinder_pending_play_count", 1);
    cinder_harness_script("cinder_pending_play_start", 0);
    cinder_harness_pending_play_uri_set(0, "/music/first.flac");
    cinder_harness_script("cinder_zappin_take_handoff_confirmed", 1);
    cinder_harness_play_position_at(23000, 0, 180000);
    cinder_harness_tap_at(20000, 240, 400);
    cinder_harness_tap_at(22000, 240, 400);
    cinder_harness_set_budget_ms(25000);
    cinder_harness_run();

    check_eq(cinder_harness_count("cinder_audio_play_tracks"), 2,
             "Full submits the selected URI after its preview");
    check_eq(cinder_harness_count("cinder_set_now_playing_uri"), 2,
             "same-URI Full waits without an early duplicate confirmation");
    check(cinder_harness_last_ms("cinder_set_now_playing_uri") >= 23000,
          "confirmation waits until PlayerService reports the reset position");
    check_eq(cinder_harness_arg("cinder_set_now_playing_uri", 1), 0,
             "the confirmation carries measured zero progress from the service");
    check_eq(cinder_harness_count("cinder_zappin_take_handoff_confirmed"), 1,
             "shell consumes the FFI's explicit hold-release confirmation event");
}

static void s_zappin_explicit_selection_handoff_after_success(void) {
    zappin_shell_preview_setup();
    static const long long taps[] = {52, 8};
    cinder_harness_script_seq("cinder_tap", taps, 2);
    cinder_harness_script("cinder_pending_play_count", 2);
    cinder_harness_script("cinder_pending_play_start", 0);
    cinder_harness_script("cinder_zappin_abandon_for_normal_play", 1);
    cinder_harness_script("cinder_zappin_take_handoff_confirmed", 1);
    cinder_harness_pending_play_uri_set(0, "/music/first.flac");
    cinder_harness_pending_play_uri_set(1, "/music/second.flac");
    cinder_harness_play_position_at(23000, 0, 180000);
    cinder_harness_tap_at(20000, 240, 400);
    cinder_harness_tap_at(22000, 240, 400);
    cinder_harness_set_budget_ms(25000);
    cinder_harness_run();

    check_eq(cinder_harness_count("cinder_audio_play_tracks"), 2,
             "the explicit same-URI selection reaches PlayerService");
    check_eq(cinder_harness_count("cinder_zappin_abandon_for_normal_play"), 1,
             "the dedicated fresh-listen handoff runs once");
    check(cinder_harness_last_ms("cinder_audio_play_tracks")
          <= cinder_harness_first_ms("cinder_zappin_abandon_for_normal_play"),
          "the handoff is armed only after the new sequence succeeds");
    check_eq(cinder_harness_arg("cinder_set_now_playing_uri",
             cinder_harness_count("cinder_set_now_playing_uri") - 1), 0,
             "same-URI selection releases hold only after real position resets to zero");
    check_eq(cinder_harness_count("cinder_zappin_take_handoff_confirmed"), 1,
             "ordinary same-URI selection consumes explicit hold confirmation");
}

static void s_zappin_selection_failure_does_not_arm_handoff(void) {
    zappin_shell_preview_setup();
    static const long long taps[] = {52, 8};
    static const long long play_results[] = {0, -1};
    cinder_harness_script_seq("cinder_tap", taps, 2);
    cinder_harness_script_seq("cinder_audio_play_tracks", play_results, 2);
    cinder_harness_script("cinder_pending_play_count", 1);
    cinder_harness_script("cinder_pending_play_start", 0);
    cinder_harness_pending_play_uri_set(0, "/music/first.flac");
    cinder_harness_tap_at(20000, 240, 400);
    cinder_harness_tap_at(22000, 240, 400);
    cinder_harness_set_budget_ms(25000);
    cinder_harness_run();
    check_eq(cinder_harness_count("cinder_zappin_abandon_for_normal_play"), 0,
             "a failed sequence never arms the ordinary-play handoff");
}

static void s_zappin_selection_failure_can_resume_old_queue(void) {
    zappin_shell_preview_setup();
    static const long long taps[] = {52, 8, 1};
    static const long long play_results[] = {0, -1, 0};
    cinder_harness_script_seq("cinder_tap", taps, 3);
    cinder_harness_script_seq("cinder_audio_play_tracks", play_results, 2);
    cinder_harness_script("cinder_zappin_take_handoff_confirmed", 1);
    cinder_harness_script("cinder_zappin_prepare_normal_queue", 1);
    cinder_harness_script("cinder_play_position_ms", 12000);
    cinder_harness_script("cinder_pending_play_count", 2);
    cinder_harness_script("cinder_pending_play_start", 0);
    cinder_harness_pending_play_uri_set(0, "/music/first.flac");
    cinder_harness_pending_play_uri_set(1, "/music/second.flac");
    cinder_harness_tap_at(20000, 240, 400);
    cinder_harness_tap_at(22000, 240, 400);
    cinder_harness_tap_at(24000, 240, 400);
    cinder_harness_set_budget_ms(27000);
    cinder_harness_run();

    char uri[128] = {};
    check_eq(cinder_harness_count("cinder_audio_play_tracks"), 2,
             "the failed explicit selection does not create a second sample sequence");
    check(cinder_harness_count("cinder_audio_pause") >= 1,
          "the failed selection pauses its old preview sample");
    check_eq(cinder_harness_audio_queue_count(), 2,
             "the normal retry restores the original multi-track queue");
    check(cinder_harness_audio_queue_uri(0, uri, sizeof uri) > 0
          && !std::strcmp(uri, "/music/first.flac"), "recovery restores the original queue head");
    check_eq(cinder_harness_arg("cinder_audio_seek_ms",
             cinder_harness_count("cinder_audio_seek_ms") - 1), 12000,
             "recovery restores the pre-preview bookmark");
    check_eq(cinder_harness_count("cinder_audio_play"), 1,
             "ordinary Play resumes only after sequence and bookmark restoration");
    check_eq(cinder_harness_count("cinder_zappin_prepare_normal_queue"), 1,
             "the retry prepares the saved ordinary queue");
}

static void s_zappin_aba_stale_uri_waits_for_reset_position(void) {
    zappin_shell_preview_setup();
    cinder_harness_script("cinder_zappin_candidate_count", 3);
    static const long long taps[] = {57, 52, 55, 55};
    static const long long nexts[] = {1, 2};
    cinder_harness_script_seq("cinder_tap", taps, 4);
    cinder_harness_script_seq("cinder_zappin_advance", nexts, 2);
    cinder_harness_script("cinder_zappin_confirm_candidate", 1);
    cinder_harness_state_set_at(25500, "shell_audio_uri_override", 1); // old A callback
    cinder_harness_play_position_at(25500, 62000, 180000);
    cinder_harness_play_position_at(28000, 0, 180000);
    cinder_harness_state_set_at(28000, "shell_audio_uri_override", 0); // new request reset
    cinder_harness_tap_at(19000, 240, 400);
    cinder_harness_tap_at(20000, 240, 400);
    cinder_harness_tap_at(23000, 240, 400);
    cinder_harness_tap_at(27000, 240, 400);
    cinder_harness_set_budget_ms(31000);
    cinder_harness_run();

    check_eq(cinder_harness_count("cinder_audio_play_tracks"), 3,
             "the shell submits the A/B/A preview sequence");
    check_eq(cinder_harness_count_between("cinder_zappin_confirm_candidate", 26000, 28000), 0,
             "the stale A URI and its old nonzero position cannot confirm occurrence three");
    check_eq(cinder_harness_count_between("cinder_audio_seek_ms", 26000, 28000), 0,
             "the shell does not seek on the stale A snapshot");
    check_eq(cinder_harness_count_between("cinder_zappin_set_source", 26000, 28000), 0,
             "the page does not publish a source before the new request resets");
    check_eq(cinder_harness_count_between("cinder_zappin_confirm_candidate", 28000, 31000), 1,
             "the third occurrence confirms after the new reset position arrives");
}

static void s_zappin_active_length_switch_applies_to_future_candidate(void) {
    zappin_shell_preview_setup();
    static const long long taps[] = {52, 57, 55}; // start, choose 15 s, move to next
    static const long long lengths[] = {4000, 15000};
    static const long long advances[] = {1, -1};
    cinder_harness_script_seq("cinder_tap", taps, 3);
    cinder_harness_script_seq("cinder_zappin_candidate_length", lengths, 2);
    cinder_harness_script_seq("cinder_zappin_advance", advances, 2);
    cinder_harness_play_position_at(23000, 0, 180000);
    cinder_harness_tap_at(20000, 240, 400);
    cinder_harness_tap_at(21500, 400, 450);
    cinder_harness_tap_at(22000, 400, 530);
    cinder_harness_set_budget_ms(25000);
    cinder_harness_run();

    check_eq(cinder_harness_count("cinder_audio_play_tracks"), 2,
             "the current sample stays bounded while the next candidate is submitted");
    check(cinder_harness_count("cinder_zappin_set_progress_length") >= 2,
          "both confirmed candidate lengths reach the live preview state");
    check_eq(cinder_harness_arg("cinder_zappin_set_progress_length", 0), 4000,
             "changing the selector does not extend the already-running four-second sample");
    check_eq(cinder_harness_arg("cinder_zappin_set_progress_length",
             cinder_harness_count("cinder_zappin_set_progress_length") - 1), 15000,
             "the next candidate uses the newly selected fifteen-second bound");
}

static void s_zappin_pause_during_uri_wait_stays_paused_after_confirmation(void) {
    zappin_shell_preview_setup();
    static const long long taps[] = {52, 1}; // start, pause before the requested URI is reported
    cinder_harness_script_seq("cinder_tap", taps, 2);
    cinder_harness_state_set("shell_audio_uri_override", 2); // start with a stale URI
    cinder_harness_state_set_at(20500, "shell_audio_uri_override", 2); // stale/nonmatching URI
    cinder_harness_state_set_at(23000, "shell_audio_uri_override", 0); // matching URI arrives
    cinder_harness_tap_at(20000, 240, 400);
    cinder_harness_tap_at(21500, 240, 400);
    cinder_harness_set_budget_ms(25000);
    cinder_harness_run();

    check_eq(cinder_harness_count_between("cinder_zappin_confirm_candidate", 20000, 23000), 0,
             "a different live URI cannot confirm the pending preview");
    check_eq(cinder_harness_count_between("cinder_zappin_confirm_candidate", 23000, 25000), 1,
             "the matching delayed URI confirms once after the user pauses");
    check_eq(cinder_harness_count("cinder_audio_seek_ms"), 1,
             "confirmation seeks the planned start once after the URI matches");
    check_eq(cinder_harness_count("cinder_audio_pause"), 1,
             "the user's pause reaches the service while the URI is in flight");
    check_eq(cinder_harness_count("cinder_audio_play"), 0,
             "the delayed confirmation never resumes after the user's pause");
}

static void s_zappin_pause_resume_keeps_the_same_preview_sequence(void) {
    zappin_shell_preview_setup();
    static const long long taps[] = {52, 1, 1}; // start, pause, resume
    cinder_harness_script_seq("cinder_tap", taps, 3);
    cinder_harness_script("cinder_zappin_candidate_length", 15000);
    cinder_harness_tap_at(20000, 240, 400);
    cinder_harness_tap_at(21500, 240, 400);
    cinder_harness_tap_at(23000, 240, 400);
    cinder_harness_set_budget_ms(25000);
    cinder_harness_run();

    check_eq(cinder_harness_count("cinder_audio_play_tracks"), 1,
             "Pause and resume keep the existing one-URI preview sequence");
    check_eq(cinder_harness_count("cinder_zappin_confirm_candidate"), 1,
             "the candidate is confirmed once and remains the current preview");
    check_eq(cinder_harness_count("cinder_audio_pause"), 1,
             "Pause reaches PlayerService");
    check_eq(cinder_harness_count("cinder_audio_play"), 1,
             "resume continues the same preview through ordinary Play");
    check_eq(cinder_harness_count("cinder_zappin_end"), 0,
             "pausing and resuming does not end the finite preview pass");
}

static void s_zappin_end_play_restore_failure_stays_paused(void) {
    zappin_shell_preview_setup();
    static const long long taps[] = {52, 53, 1};
    cinder_harness_script_seq("cinder_tap", taps, 3);
    cinder_harness_script("cinder_zappin_prepare_normal_queue", 0);
    cinder_harness_tap_at(20000, 240, 400);
    cinder_harness_tap_at(21500, 240, 400);
    cinder_harness_tap_at(23000, 240, 400);
    cinder_harness_set_budget_ms(25000);
    cinder_harness_run();

    check_eq(cinder_harness_count("cinder_audio_play_tracks"), 1,
             "failed resume does not replace the paused preview with a partial sequence");
    check_eq(cinder_harness_count("cinder_audio_play"), 0,
             "ordinary Play is not sent to the paused preview after restore failure");
    check_eq(cinder_harness_count("cinder_audio_pause"), 1,
             "the preview remains paused after resume restoration fails");
    check_eq(cinder_harness_count("cinder_toast_key"), 1,
             "a localized restoration failure is shown after End");
    check_eq(cinder_harness_count("now-playing:under-the-ipc-guard"), 0,
             "a slow card while the UI hears of the song is not unwound (#83)");
    check_eq(cinder_harness_count("cinder_set_now_playing_uri"), 1,
             "failed restoration sends no ordinary-play handoff to release the hold");
}

static void s_queue_edit_is_seamless_without_preview(void) {
    healthy_device();
    cinder_harness_input_enable();
    static const long long taps[] = {8, 36}; // ordinary selection, then apply queue edit
    cinder_harness_script_seq("cinder_tap", taps, 2);
    cinder_harness_script("cinder_pending_play_count", 2);
    cinder_harness_script("cinder_take_queue_flush", 1);
    cinder_harness_pending_play_uri_set(0, "/music/first.flac");
    cinder_harness_pending_play_uri_set(1, "/music/second.flac");
    cinder_harness_script("cinder_play_position_ms", 42000);
    cinder_harness_script("cinder_audio_is_playing", 1);
    cinder_harness_play_position(42000, 180000);
    cinder_harness_tap_at(20000, 240, 400);
    cinder_harness_tap_at(23000, 240, 400);
    cinder_harness_set_budget_ms(25000);
    cinder_harness_run();
    check(cinder_harness_count("cinder_audio_edit_sequence") >= 1,
          "ordinary queue edit uses the in-place PlayerService path");
    check_eq(cinder_harness_count("cinder_audio_seek_ms"), 0,
             "ordinary queue edit never seeks into the current song");
    check_eq(cinder_harness_count("cinder_audio_play"), 0,
             "ordinary queue edit preserves the existing transport intent");
    check_eq(cinder_harness_count("cinder_zappin_abandon_for_normal_play"), 1,
             "ordinary selection checks for a preview hold exactly once");
    check_eq(cinder_harness_arg("cinder_set_now_playing_uri", 0), 0,
             "without a preview a track change is reported at 0, as on main");
}

static void s_paused_queue_edit_preserves_pause(void) {
    healthy_device();
    cinder_harness_input_enable();
    static const long long taps[] = {8, 36};
    cinder_harness_script_seq("cinder_tap", taps, 2);
    cinder_harness_script("cinder_pending_play_count", 2);
    cinder_harness_script("cinder_take_queue_flush", 1);
    cinder_harness_pending_play_uri_set(0, "/music/first.flac");
    cinder_harness_pending_play_uri_set(1, "/music/second.flac");
    cinder_harness_script("cinder_play_position_ms", 42000);
    cinder_harness_script("cinder_audio_is_playing", 0);
    cinder_harness_play_position(42000, 180000);
    cinder_harness_tap_at(20000, 240, 400);
    cinder_harness_tap_at(23000, 240, 400);
    cinder_harness_set_budget_ms(25000);
    cinder_harness_run();
    check(cinder_harness_count("cinder_audio_edit_sequence") >= 1,
          "paused ordinary queue edit updates the in-place sequence");
    check_eq(cinder_harness_count("cinder_audio_seek_ms"), 0,
             "paused queue edit does not seek");
    check_eq(cinder_harness_count("cinder_audio_play"), 0,
             "paused queue edit preserves the paused transport state");
}

static void s_bookmark_selection_does_not_arm_preview_handoff(void) {
    healthy_device();
    cinder_harness_input_enable();
    cinder_harness_script("cinder_tap", 8);
    cinder_harness_script("cinder_pending_play_count", 1);
    cinder_harness_pending_play_uri_set(0, "/books/chapter.mp3");
    cinder_harness_script("cinder_take_play_seek_ms", 754000);
    cinder_harness_script("cinder_audio_is_playing", 1);
    cinder_harness_play_position(754000, 900000);
    cinder_harness_tap_at(20000, 240, 400);
    cinder_harness_set_budget_ms(30000);
    cinder_harness_run();
    check_eq(cinder_harness_arg("cinder_audio_seek_ms", 0), 754000,
             "ordinary audiobook selection restores its saved bookmark");
    check_eq(cinder_harness_count("cinder_zappin_abandon_for_normal_play"), 1,
             "ordinary audiobook selection checks but does not assume a preview hold");
    check_range(cinder_harness_count_between("cinder_audio_current_uri", 23000, 30000), 0, 1,
                "ordinary audiobook playback does not force recurring URI reads");
}

static void s_zappin_full_failure_pauses_sample_and_keeps_retry_state(void) {
    zappin_shell_preview_setup();
    static const long long taps[] = {52, 54};
    static const long long play_rc[] = {0, -1, 0};
    cinder_harness_script_seq("cinder_tap", taps, 2);
    cinder_harness_script_seq("cinder_audio_play_tracks", play_rc, 2);
    cinder_harness_state_set("shell_audio_uri_override", 1);
    cinder_harness_play_position(0, 180000);
    cinder_harness_script("cinder_pending_play_count", 1);
    cinder_harness_pending_play_uri_set(0, "/music/first.flac");
    cinder_harness_tap_at(20000, 240, 400);
    cinder_harness_tap_at(22000, 240, 400);
    cinder_harness_set_budget_ms(26000);
    cinder_harness_run();
    check_eq(cinder_harness_count("cinder_audio_play_tracks"), 2,
             "Full transfer failure is injected after the sample starts");
    check(cinder_harness_count("cinder_audio_pause") >= 1,
          "failed Full pauses the old sample after cancelling its timer");
    check_eq(cinder_harness_count("cinder_audio_play"), 0,
             "failed Full leaves the transport paused");
}

static void s_zappin_full_failure_can_resume_normal_queue(void) {
    zappin_shell_preview_setup();
    static const long long taps[] = {52, 54, 1};
    static const long long play_rc[] = {0, -1, 0};
    cinder_harness_script_seq("cinder_tap", taps, 3);
    cinder_harness_script_seq("cinder_audio_play_tracks", play_rc, 3);
    cinder_harness_script("cinder_zappin_prepare_normal_queue", 1);
    cinder_harness_script("cinder_play_position_ms", 12000);
    cinder_harness_script("cinder_pending_play_count", 2);
    cinder_harness_script("cinder_pending_play_start", 0);
    cinder_harness_pending_play_uri_set(0, "/music/first.flac");
    cinder_harness_pending_play_uri_set(1, "/music/second.flac");
    cinder_harness_tap_at(20000, 240, 400);
    cinder_harness_tap_at(22000, 240, 400);
    cinder_harness_tap_at(24000, 240, 400);
    cinder_harness_set_budget_ms(27000);
    cinder_harness_run();
    check_eq(cinder_harness_count("cinder_audio_edit_sequence"), 1,
             "ordinary Play restores the multi-track sequence after Full fails");
    check_eq(cinder_harness_count("cinder_audio_seek_ms"), 2,
             "candidate start and ordinary retry each seek once");
    check_eq(cinder_harness_arg("cinder_audio_seek_ms", 0), 62000,
             "candidate began at its real SABI preview start");
    check_eq(cinder_harness_arg("cinder_audio_seek_ms", 1), 12000,
             "ordinary retry restores the saved offset");
    check_eq(cinder_harness_count("cinder_audio_play"), 1,
             "ordinary queue resumes only after restoration succeeds");
}

static void s_zappin_restore_seek_failure_stays_paused_then_next_recovers(void) {
    zappin_shell_preview_setup();
    static const long long taps[] = {52, 53, 1, 2};
    static const long long seek_rc[] = {0, -1, 0};
    cinder_harness_script_seq("cinder_tap", taps, 4);
    cinder_harness_script_seq("cinder_audio_seek_ms", seek_rc, 3);
    cinder_harness_script("cinder_zappin_prepare_normal_queue", 1);
    cinder_harness_script("cinder_play_position_ms", 12000);
    cinder_harness_script("cinder_pending_play_count", 2);
    cinder_harness_script("cinder_pending_play_start", 0);
    cinder_harness_pending_play_uri_set(0, "/music/first.flac");
    cinder_harness_pending_play_uri_set(1, "/music/second.flac");
    cinder_harness_tap_at(20000, 240, 400);
    cinder_harness_tap_at(21000, 240, 400);
    cinder_harness_tap_at(22000, 240, 400);
    cinder_harness_tap_at(24000, 240, 400);
    cinder_harness_set_budget_ms(27000);
    cinder_harness_run();
    check_eq(cinder_harness_count("cinder_audio_seek_ms"), 3,
             "failed restore seek is retried on the later explicit Next action");
    check_eq(cinder_harness_count("cinder_audio_next_track"), 1,
             "Next reaches PlayerService only after the original queue and seek recover");
    check(cinder_harness_count("cinder_audio_pause") >= 1,
          "failed restore seek pauses the old sample before retry");
}

static void s_zappin_handoff_timeout_full_releases_without_retry(void) {
    zappin_shell_preview_setup();
    // Preview, explicit Full, then PlayerService never reports the reset position. The bounded
    // poll gives up after 15 s and RELEASES the FFI hold (the fresh track from zero) instead of
    // leaving persistence held until some later Play; that Play is then an ordinary one.
    static const long long taps[] = {52, 54};
    static const long long play_actions[] = {1, 1}; // CINDER_ACT_PLAYPAUSE for AVRCP PAUSE/PLAY
    cinder_harness_script_seq("cinder_tap", taps, 2);
    cinder_harness_script_seq("cinder_input", play_actions, 2);
    cinder_harness_script("cinder_pending_play_count", 1);
    cinder_harness_script("cinder_pending_play_start", 0);
    cinder_harness_pending_play_uri_set(0, "/music/first.flac");
    cinder_harness_play_position_at(21000, 0, 180000);     // confirm preview URI
    cinder_harness_play_position_at(21500, 62000, 180000); // stale sample offset, never resets
    cinder_harness_tap_at(20000, 240, 400);
    cinder_harness_tap_at(22000, 240, 400);
    cinder_harness_key_at(41000, 201, 1);
    cinder_harness_key_at(41200, 201, 0);
    cinder_harness_key_at(43000, 200, 1);
    cinder_harness_key_at(43200, 200, 0);
    cinder_harness_set_budget_ms(47000);
    cinder_harness_run();

    check_eq(cinder_harness_count_between("cinder_zappin_confirm_handoff", 22000, 47000), 0,
             "stale sample progress never confirms Full");
    check_eq(cinder_harness_count_between("cinder_zappin_abandon", 36000, 39000), 1,
             "the 15 s timeout releases the hold itself");
    check_eq(cinder_harness_count("cinder_audio_play_tracks"), 2,
             "no re-submission: Play after the timeout is an ordinary Play");
    check(cinder_harness_count_between("cinder_audio_play", 43000, 47000) >= 1,
          "the later Play reaches PlayerService as a plain Play");
    check_range(cinder_harness_count_between("cinder_audio_current_uri", 40000, 47000), 0, 2,
                "no confirmation poll keeps running after the release");
}

static void s_zappin_handoff_timeout_restore_releases_without_retry(void) {
    zappin_shell_preview_setup();
    static const long long taps[] = {52, 53, 1, 1, 1}; // preview, End, Play, then Pause/Play
    cinder_harness_script_seq("cinder_tap", taps, 5);
    cinder_harness_script("cinder_zappin_prepare_normal_queue", 1);
    cinder_harness_script("cinder_pending_play_count", 2);
    cinder_harness_script("cinder_pending_play_start", 0);
    cinder_harness_pending_play_uri_set(0, "/music/first.flac");
    cinder_harness_pending_play_uri_set(1, "/music/second.flac");
    cinder_harness_script("cinder_play_position_ms", 12000);
    cinder_harness_play_position_at(21000, 0, 180000);      // current preview confirms
    cinder_harness_play_position_at(25000, 62000, 180000); // restore never reaches the bookmark
    cinder_harness_tap_at(20000, 240, 400);
    cinder_harness_tap_at(21500, 240, 400);
    cinder_harness_tap_at(23000, 240, 400);
    cinder_harness_tap_at(41000, 240, 400);
    cinder_harness_tap_at(43000, 240, 400);
    cinder_harness_set_budget_ms(47000);
    cinder_harness_run();

    check_eq(cinder_harness_count("cinder_zappin_prepare_normal_queue"), 1,
             "the restore is handed over once");
    check_eq(cinder_harness_count_between("cinder_zappin_abandon", 37000, 40000), 1,
             "the timed-out restore releases the hold (the FFI puts the bookmark back)");
    check_eq(cinder_harness_count("cinder_audio_seek_ms"), 2,
             "the preview start and the one restore seek; nothing is re-sought after the timeout");
    check_eq(cinder_harness_count_between("cinder_audio_play_tracks", 40000, 47000), 0,
             "Pause/Play after the release does not resubmit the queue");
}

// B2: starting a preview drops a boot/FM/USB resume still armed, so a Pause→Play after the
// preview hands back can never replay that older snapshot.
static void s_zappin_start_cancels_pending_resume(void) {
    zappin_shell_preview_setup();
    cinder_harness_script("cinder_tap", 52);
    cinder_harness_tap_at(20000, 240, 400);
    cinder_harness_set_budget_ms(22000);
    cinder_harness_run();
    check(cinder_harness_count_between("cinder_resume_cancel", 20000, 22000) >= 1,
          "an accepted preview start cancels the pending resume");
    check(cinder_harness_last_ms("cinder_resume_cancel")
          <= cinder_harness_first_ms("cinder_audio_play_tracks"),
          "…before the first sample replaces PlayerService's sequence");
}

// S1: after End, nothing but a restore may resume — not even after a queue action arrives.
static void s_zappin_end_queue_change_then_play_restores(void) {
    zappin_shell_preview_setup();
    static const long long taps[] = {52, 53, 36, 1}; // preview, End, queue action, Play
    cinder_harness_script_seq("cinder_tap", taps, 4);
    cinder_harness_script("cinder_zappin_prepare_normal_queue", 1);
    cinder_harness_script("cinder_play_position_ms", 12000);
    cinder_harness_script("cinder_pending_play_count", 2);
    cinder_harness_script("cinder_pending_play_start", 0);
    cinder_harness_pending_play_uri_set(0, "/music/first.flac");
    cinder_harness_pending_play_uri_set(1, "/music/second.flac");
    cinder_harness_tap_at(20000, 240, 400);
    cinder_harness_tap_at(21500, 240, 400);
    cinder_harness_tap_at(22500, 240, 400);
    cinder_harness_tap_at(23500, 240, 400);
    cinder_harness_set_budget_ms(26000);
    cinder_harness_run();
    check_eq(cinder_harness_count("cinder_zappin_abandon_internal_mutation"), 0,
             "a queue action after End does not cancel a pass that is not running");
    check_eq(cinder_harness_count("cinder_zappin_prepare_normal_queue"), 1,
             "Play after End still restores the pre-preview queue");
    check_eq(cinder_harness_arg("cinder_audio_seek_ms", cinder_harness_count("cinder_audio_seek_ms") - 1),
             12000, "…at the pre-preview bookmark");
}

// S6: without a preview, a failed pick leaves the music alone, exactly as main does.
static void s_play_index_failure_without_preview_leaves_music(void) {
    healthy_device();
    cinder_harness_input_enable();
    cinder_harness_script("cinder_tap", 8);
    cinder_harness_script("cinder_audio_play_tracks", -1);
    cinder_harness_script("cinder_pending_play_count", 1);
    cinder_harness_pending_play_uri_set(0, "/music/first.flac");
    cinder_harness_tap_at(20000, 240, 400);
    cinder_harness_set_budget_ms(23000);
    cinder_harness_run();
    check_eq(cinder_harness_count("cinder_audio_play_tracks"), 1, "the pick was attempted");
    check_eq(cinder_harness_count("cinder_audio_pause"), 0, "the current music is not paused");
    check_eq(cinder_harness_count("cinder_toast_key"), 0, "no preview toast without a preview");
}

// S6: an ordinary boot resume keeps main's semantics: a refused seek is logged and ignored.
static void s_resume_seek_failure_is_ignored_without_preview(void) {
    healthy_device();
    cinder_harness_input_enable();
    cinder_harness_script("cinder_tap", 1);
    cinder_harness_script("cinder_resume_take_pending", 1);
    cinder_harness_script("cinder_pending_play_count", 2);
    cinder_harness_script("cinder_pending_play_start", 0);
    cinder_harness_pending_play_uri_set(0, "/music/first.flac");
    cinder_harness_pending_play_uri_set(1, "/music/second.flac");
    cinder_harness_state_set("shell_audio_uri_override", 1); // service still on the same song
    cinder_harness_script("cinder_audio_edit_sequence", -1); // …but the in-place edit fails
    cinder_harness_script("cinder_play_position_ms", 30000);
    cinder_harness_script("cinder_audio_seek_ms", -1);
    cinder_harness_tap_at(20000, 240, 400); // the transport starts as "playing": this pauses
    cinder_harness_tap_at(21000, 240, 400); // …and this is the first Play, which resumes
    cinder_harness_set_budget_ms(23000);
    cinder_harness_run();
    check_eq(cinder_harness_count("cinder_audio_play_tracks"), 1, "the resumed queue is handed over");
    check_eq(cinder_harness_arg("cinder_audio_seek_ms", 0), 30000, "the saved offset is sought");
    check_eq(cinder_harness_count_between("cinder_audio_pause", 21000, 23000), 0,
             "a refused seek does not pause an ordinary resume");
    check_eq(cinder_harness_count("cinder_notify_seek_ms"), 1,
             "the bar follows the requested offset, as on main");
}

// 12-14: a cast that ended on the song it began with. The player is still paused on that song, so the
// list goes in place, and nothing moved it to where the speaker got to.
static void resume_on_the_same_song(int service_ms) {
    healthy_device();
    cinder_harness_input_enable();
    cinder_harness_script("cinder_tap", 1);
    cinder_harness_script("cinder_resume_take_pending", 1);
    cinder_harness_script("cinder_pending_play_count", 1);
    cinder_harness_pending_play_uri_set(0, "/music/first.flac");
    cinder_harness_state_set("shell_audio_uri_override", 1);
    cinder_harness_script("cinder_play_position_ms", 98000);
    cinder_harness_play_position(service_ms, 304000);
    cinder_harness_script("cinder_resume_load", 1); // paused, so the first press is a Play
    cinder_harness_tap_at(20000, 240, 400);
    cinder_harness_set_budget_ms(23000);
    cinder_harness_run();
    check_eq(cinder_harness_count("cinder_audio_play_tracks"), 0, "the song is not reopened");
    check_eq(cinder_harness_count("cinder_audio_play"), 1, "and it plays");
}
static void s_resume_same_song_elsewhere(void) {
    resume_on_the_same_song(12000);
    check_eq(cinder_harness_count("cinder_audio_seek_ms"), 1, "it moves once");
    check_eq(cinder_harness_arg("cinder_audio_seek_ms", 0), 98000, "…to the place asked for");
}
static void s_resume_same_song_in_place(void) {
    resume_on_the_same_song(97000);
    check_eq(cinder_harness_count("cinder_audio_seek_ms"), 0, "a second's difference is no seek");
}

struct Scenario { const char* name; void (*fn)(void); const char* what; };
// ── a long press on a still finger ───────────────────────────────────────────────────────────
// 2026-10-24 on the player: a held song row played on the lift instead of queueing. The hold tick
// also required "this SYN frame carried a position", which every SYN_REPORT clears, so between
// frames — where the tick runs — no hold ever fired, for Up Next's lift as well as Play next.
static void s_still_finger_is_a_hold(void) {
    healthy_device();
    cinder_harness_input_enable();
    cinder_harness_press_at(20000, 240, 400, 600);
    cinder_harness_tap_at(22000, 240, 400);
    cinder_harness_set_budget_ms(25000);
    cinder_harness_run();

    check_eq(cinder_harness_count_between("cinder_reorder_begin_hold", 20000, 20700), 1,
             "a finger held still for 600 ms is offered as a hold");
    check_eq(cinder_harness_count_between("cinder_reorder_begin_hold", 21000, 25000), 0,
             "…and a 100 ms tap is not");
}

static const Scenario kScenarios[] = {
    {"zappin-restore-zero", s_zappin_restore_zero_checkpoint, "restore an exact zero bookmark after preview"},
    {"zappin-restore-different-uri", s_zappin_restore_different_uri_checkpoint, "restore a bookmark belonging to another URI"},
    { "resume-same-song-elsewhere", s_resume_same_song_elsewhere, "Play goes on where a speaker left the same song" },
    { "resume-same-song-in-place", s_resume_same_song_in_place, "…and does not seek when it is there already" },
    { "resume-no-seek-when-play-failed", s_resume_no_seek_when_play_failed, "a resume that did not start seeks nothing" },
    { "book-seek", s_book_seek, "an audiobook starts at the place the listener left it" },
    { "book-no-seek-for-music", s_book_no_seek_for_music, "…and music is never sought to" },
    { "book-no-seek-when-play-failed", s_book_no_seek_when_play_failed, "…nor is a play that did not start" },
    {"rx-codec-offer", s_rx_offers_codecs_before_wait_and_reoffers_after_idle,
     "receiver advertises AAC and LDAC before waiting, and restores them after idle self-heal"},
    {"rx-codec-setter-fail", s_rx_setter_failure_does_not_skip_wait,
     "receiver continues its existing wait sequence when codec setters reject"},
    {"rx-codec-reentry", s_rx_reentry_reoffers_codecs,
     "leaving and re-entering receiver mode reapplies codec capabilities"},
    {"rx-no-player-service", s_rx_missing_service_degrades,
     "a missing receiver service keeps Home alive"},
    {"fm-off-for-a-song", s_fm_off_for_a_song, "a song picked while FM plays turns it off first"},
    {"rx-ldac-fault", s_rx_ldac_fault_keeps_ipc_kill_switch,
     "a guarded LDAC fault keeps the shared Sony IPC kill switch in force"},
    {"respawn-brings-up", s_respawn_brings_up, "a respawned cinder-home brings itself up unasked"},
    {"rx-holds-stage1", s_rx_holds_stage1, "receiver mode keeps the SoC out of early suspend (#64)"},
    {"dac-holds-stage1", s_usb_dac_holds_stage1, "so does a computer streaming over USB-DAC"},
    {"dac-format", s_usb_dac_tells_the_format, "…and the page is told what it streams"},
    {"dac-stop-sleeps", s_usb_dac_stopped_sleeps, "…and switching USB-DAC off lets the player sleep again"},
    {"dac-unplug-sleeps", s_usb_dac_unplugged_sleeps, "…and so does pulling the cable without switching it off"},
    {"dac-format-poll", s_usb_dac_poll_updates_format_without_listener, "the page keeps updating if Sony rejects its listener"},
    {"ll-dac-holds-stage1", s_ll_dac_holds_stage1, "low-latency USB-DAC keeps the SoC awake while it streams"},
    {"ll-dac-idle-sleeps", s_ll_dac_idle_sleeps, "…and not once the computer goes quiet"},
    {"ll-dac-stop-sleeps", s_ll_dac_stopped_sleeps, "…nor once it is switched off"},
    {"dac-mode-change",   s_usb_dac_changes_mode, "USB-DAC standard, low latency and back"},
    {"bt-dac-holds-stage1", s_bt_dac_holds_stage1, "USB-DAC to Bluetooth keeps the SoC awake while it streams"},
    {"dac-comes-back", s_usb_dac_comes_back, "…and a computer plugged in again gets its sound card back"},
    {"ipc-dead-restarts", s_ipc_dead_restarts, "a dead Sony IPC restarts Cinder once"},
    {"ipc-player-held", s_ipc_player_still_held, "a player left behind restarts the player"},
    {"ipc-player-free", s_ipc_player_let_go, "a clean soft restart is the end of it"},
    {"ipc-dead-once-a-boot", s_ipc_dead_restarts_once_a_boot, "no second soft restart in one boot"},
    {"ipc-dead-player", s_ipc_dead_restarts_the_player, "a second death restarts the player"},
    {"ipc-dead-unproven", s_ipc_dead_unproven_boot, "no restart while the boot is unproven"},
    {"ipc-dead-usb", s_ipc_dead_waits_for_usb, "no restart under USB storage"},
    {"ipc-dead-then-usb", s_ipc_dead_then_usb, "no USB storage screen while the IPC is dead"},
    {"rx-pref-ldac", s_rx_pref_ldac_only, "LDAC receiver preference is mapped to service capability flags"},
    {"rx-pref-aac", s_rx_pref_aac_only, "AAC receiver preference is mapped to service capability flags"},
    {"rx-pref-sbc", s_rx_pref_sbc_only, "SBC preference disables AAC and LDAC offers"},
    {"rx-pref-reconnect", s_rx_active_preference_reconnects_once,
     "an active receiver preference change renegotiates once in a safe order"},
    {"rx-pref-off", s_rx_inactive_preference_preserves_local_playback,
     "an inactive receiver preference is saved without disturbing local playback"},

    { "codec-bt-lit", s_codec_bt_lit, "on Bluetooth the codec goes to standby with the screen lit" },
    { "codec-jack-lit", s_codec_jack_lit, "…and on the jack a lit screen still keeps it awake" },
    { "jack-plug-lit", s_jack_plug_lit, "headphones going in do not freeze a lit screen" },
    { "wake-codec-busy", s_wake_codec_busy, "waking the player does not wait for the sound driver" },
    { "codec-refused", s_codec_refused, "a standby the driver refuses is asked again" },
    { "prev-paused", s_prev_paused, "◁ from history while paused loads the song paused" },
    { "prev-playing", s_prev_playing, "…and while playing starts it, as before" },
    { "pause-key", s_pause_key_playing, "AVRCP PAUSE and STOP pause a playing track" },
    { "pause-key-paused", s_pause_key_paused, "…and never start a paused one" },
    { "wrapper-proof", s_wrapper_proof, "the hagodaemon wrapper's trial: a healthy boot and 5 s of audio leave proof" },
    { "wrapper-proof-silent", s_wrapper_proof_silent, "…a boot that plays nothing proves only that it booted" },
    { "wrapper-proof-none", s_wrapper_proof_none, "…and a player without the wrapper writes nothing" },
    { "blank-idle",  s_idle_blank_darkens_the_panel,
      "the idle blank reaches DisplayService, not just the sysfs node" },
    { "bt-idle-off", s_bt_idle_off, "Bluetooth auto off: the radio goes off after ten minutes dark and silent" },
    { "bt-idle-off-default", s_bt_idle_off_default, "…and never while the switch is off" },
    { "blank-lock",  s_idle_blank_locks_after_five_minutes,
      "an idle blank nobody wakes locks after five minutes (touch asleep, Power wakes it)" },
    { "blank-order", s_blank_remembers_before_zeroing,
      "the service level is read before it is zeroed, so the restore has something to restore" },
    {"boot",              s_boot,                    "the app boots and brings Bluetooth up with it"},
    {"real-player",       s_real_player,             "boots on a real player's map (CINDER_HARNESS_MAP), lists what it lacks"},
    {"real-resume-play",  s_real_resume_play,        "the first ▶ after a restored boot plays the saved queue (real UI)"},
    {"real-resume-skip",  s_real_resume_skip,        "press Next before the first Play after a restart"},
#ifdef CINDER_ASYNC_PLAYER
    {"real-stuck-player", s_real_stuck_player,       "a hung player call leaves the player marked as held"},
#endif
    {"real-day-first-step", s_real_day_first_step,   "day's lowest Brightness goes below Sony's floor (real UI, v0.5)"},
    {"real-night-dark",   s_real_night_dark,         "Night coming on with the panel dark keeps it dark (real UI)"},
    {"real-msc-play",     s_real_msc_then_play,      "▶ after a USB storage session plays the queue (real UI)"},
    {"real-bt-tap",       s_real_bt_tap_row,         "tap the connected headphones to hang up, again to connect (real UI)"},
    {"real-alarm-nothing", s_real_alarm_nothing,     "an alarm with nothing to resume makes sound"},
    {"real-alarm-resume", s_real_alarm_resume,       "an alarm resumes a paused song at its own volume"},
    {"real-alarm-playing", s_real_alarm_playing,     "an alarm over music changes nothing"},
    {"real-alarm-limit",  s_real_alarm_limit,        "an alarm is held to the volume limit"},
#ifdef CINDER_APP5
    {"real-alarm-bt",     s_real_alarm_bt,           "on headphones the level goes down before the music starts"},
#endif
#if defined(CINDER_APP5) && defined(CINDER_HARNESS_REAL_FFI)
    {"real-welcome",      s_real_welcome,            "first start opens Welcome and saves the size"},
    {"real-usb-ask",      s_real_usb_ask,            "Ask waits for a choice, then restores playback after storage"},
    {"real-usb-charge",   s_real_usb_charge,         "Charge only leaves playback available on a PC cable"},
#endif
    {"msc-screen",        s_msc_screen_stays_on,     "the screen stays lit after a USB session"},
    {"msc-busy",          s_msc_busy,                "a refused USB hand-over is not retried until the cable comes out"},
    {"msc-scan",          s_msc_scan,                "the automatic hand-over waits for the index scan"},
    {"library-touched",   s_library_touched_not_changed, "a scan that changes no row does not rebuild the library"},
    {"rescan-draws",      s_rescan_keeps_drawing,    "a rescan reads the store off the frame loop, once per change"},
    {"suspend-default",   s_suspend_by_default,      "stage 1 early suspend runs by default, under a wakelock"},
    {"ram-suspend",       s_ram_suspend_opt_in,      "stage 2 by default: idle, off the cable -> wakelock released"},
    {"ram-suspend-conf",  s_ram_suspend_conf,        "a comment and a longer key do not switch it off"},
    {"ram-suspend-conf-off", s_ram_suspend_conf_off,  "no_ram_suspend in cinder_advanced.conf switches it off"},
    {"ram-suspend-off",   s_ram_suspend_default_off, "the old empty no_ram_suspend file switches it off"},
    {"ram-suspend-cable", s_ram_suspend_not_on_cable, "stage 2 never runs on the cable"},
    {"resume-count-idle", s_resume_count_left_alone, "the resume counter is not read before the wakelock goes (it can hang a restart)"},
    {"ram-resume-seen",   s_ram_resume_seen,         "a resume from RAM is noticed"},
    {"ram-resume-key",    s_ram_resume_by_key,       "…and when the Power key is what woke it"},
    {"ram-suspend-playing", s_ram_suspend_not_while_playing, "stage 2 never runs while music plays"},
    {"bt-drop-strikes",   s_bt_drop_strikes,         "a Bluetooth link lost in stage 1 stops stage 1 on Bluetooth"},
    {"bt-case-no-strike", s_bt_case_no_strike,       "…but not when the headphones paused first"},
    {"vol-tells-service", s_volume_tells_service,    "the settled jack level reaches Sony's volume service"},
    {"vol-service-bt",    s_volume_service_not_on_bt, "…but not while the route is Bluetooth"},
    {"suspend-off-file",  s_suspend_off_by_file,     "0 in cinder_suspend_s turns stage 1 off"},
    {"cpu-cap",           s_cpu_cap_follows_screen,  "max 1040 MHz while dark, restored on Power; sched once"},
    {"cpu-tune-off",      s_cpu_tune_off_by_file,    "cinder_no_cpu_tune stops sched and cap"},
    {"suspend-unplug",    s_suspend_unplug_steps_out, "a cable pulled in stage 1 steps out so the USB port can power down"},
    {"suspend-unplug-back", s_suspend_unplug_goes_back, "…and stage 1 resumes about 15 s later"},
    {"no-services",       s_no_services,             "no Sony service exists: degrade, never die"},
    {"bt-late-service",   s_bt_late_service,         "the BT service arrives after the app does"},
    {"bt-radio-up",       s_bt_radio_up_paints,      "switching Bluetooth on does not freeze the screen"},
    {"bt-switch",         s_bt_switch_follows_radio, "the UI switch follows the radio, not itself"},
    {"bt-no-self-jam",    s_bt_never_jams_itself,    "the app never arms the mode that refuses its own connects"},
    {"bt-stale-jam",      s_bt_clears_a_stale_jam,   "a retry mode left armed by anything else is cleared"},
    {"bt-quick-toggle",   s_bt_quick_toggle_is_a_new_link, "switched off and on fast, the link that comes back is a new one"},
    {"bt-codec-after-rf", s_bt_codec_follows_the_radio_up, "the codec preference reaches a radio restored at boot"},
    {"bt-disconnect-shows", s_bt_disconnect_shows_promptly, "a Disconnect tap reaches the screen once the link is down"},
    {"bt-idle-not-link",  s_bt_idle_radio_is_not_a_link, "GetBtStatus 3 with no peer is not a connection"},
    {"bt-page-in-flight", s_bt_waits_for_a_page_in_flight, "the ladder defers to a connect already on the air"},
    {"bt-tap-in-page",    s_bt_tap_waits_for_the_page, "a Devices tap during a page is asked for when it ends"},
    {"bt-tap-cancels-page", s_bt_tap_cancels_the_page, "Connect ends the player's search for other headphones first"},
    {"bt-tap-again",      s_bt_tap_again_asks_again, "a second tap asks at once when nothing is on the air"},
    {"bt-tap-own-page",   s_bt_tap_keeps_its_own_page, "…but not the search for the device that was tapped"},
    {"bt-pair-cancels-page", s_bt_pair_cancels_the_page, "Pair ends that search too, and it waits after a pairing"},
    {"rx-drops-pair",     s_rx_drops_queued_pair,    "a queued Pair does not fire in receiver mode"},
    {"rx-drops-nfc",      s_rx_drops_queued_nfc,     "…nor does a queued NFC tap"},
    {"rx-drops-connect",  s_rx_drops_queued_connect, "a queued Connect is not replayed after receiver mode"},
    {"rx-refuses-pair",   s_rx_refuses_pair_and_connect, "Pair, Connect and a tap are refused in receiver mode, and work after"},
    {"rx-radio-up",       s_rx_radio_up_does_not_connect, "…nor does the connect that follows switching the radio on"},
    {"bt-pair-radio-cycle", s_bt_radio_cycle_drops_pair, "the radio off and on drops a queued Pair"},
    {"bt-idle-poll",      s_bt_idle_poll_rate,       "the idle Bluetooth poll backs off"},
    {"async-library",     s_async_library,           "the boot library build on its own thread: frames go on, Sony calls wait"},
    {"async-library-never", s_async_library_never_opens, "…and a store that never opens does not hold the loop"},
    {"stalled-bringup",   s_stalled_bringup,         "bring-up that never completes must not freeze the app"},
    {"dark-playing",      s_dark_playing,            "panel dark, BT playing: the state the device lives in"},
    {"log-volume",        s_log_volume,              "the log is a flash write: keep it rare"},
    {"jack-unplug",       s_jack_unplug,             "headphones out mid-track pauses playback"},
    {"jack-btl-unplug",   s_jack_balanced_unplug,    "…and so does the 4.4 mm balanced plug of a ZX300"},
    {"jack-btl-stays",    s_jack_balanced_stays,     "a 3.5 mm unplug leaves the balanced jack and its amp alone"},
    {"jack-linear-amp",   s_jack_linear_amp,         "the linear amp option still works on the 3.5 mm jack"},
    {"dsd-off-zx300",     s_dsd_off_zx300,           "native DSD off again leaves both jacks of a ZX300 as they started"},
    {"dsd-off-a50",       s_dsd_off_a50,             "…and converts again on an A50"},
    {"dsd-untouched",     s_dsd_untouched,           "native DSD never switched on sends Sony's service nothing"},
    {"dsd-se-fails",      s_dsd_se_fails,            "a half-done on does not become the state off restores"},
    {"dsd-mode-fails",    s_dsd_mode_fails,          "…nor does the other half"},
    {"dsd-off-in-retry",  s_dsd_off_in_retry,        "off before the retry still undoes what landed"},
    {"dsd-off-half",      s_dsd_off_half,            "on again after half an off is sent again"},
    {"dsd-both-fail",     s_dsd_both_fail,           "nothing landed: off has nothing to undo"},
    {"dsd-toggles",       s_dsd_toggles,             "repeated toggles end as the player started"},
    {"dsd-zx300-fails",   s_dsd_zx300_fails,         "a ZX300 keeps both jacks native through a failed write"},
    {"bug-report",        s_bug_report,              "About's row saves a report off the screen's thread"},
    {"usb-msc",           s_usb_msc,                 "a PC appearing hands over the volume, once"},
    {"msc-cycle",         s_msc_cycle,               "cable in and out: the whole mass-storage round trip"},
    {"card-space",        s_card_space,              "the SD card is never asked for its space on the app's own thread"},
    {"msc-update",        s_msc_update,              "an update package copied over USB stops the automatic scan"},
    {"msc-music",         s_msc_music,               "an ordinary USB session is followed by a scan"},
    {"autooff-idle",      s_auto_off_idle,           "idle and silent: power off, and back off if it fails"},
    {"autooff-playing",   s_auto_off_playing,        "never power off while audio is playing"},
    {"autooff-charging",  s_auto_off_charging,       "never power off a device on a charger"},
    {"lowbatt-off",       s_low_battery_not_charging, "critical battery, no charger (\"Not charging\"): power off"},
    {"lowbatt-discharging", s_low_battery_discharging, "critical battery reported as \"Discharging\": power off"},
    {"lowbatt-charger",   s_low_battery_on_charger,  "critical battery on a charger: stay up"},
    {"lowbatt-warn",      s_low_battery_warns,       "low battery on battery: warn, do not power off"},
    {"batt-dip",          s_battery_dip_does_not_power_off, "a sagging voltage gauge does not switch the player off"},
    {"batt-plug",         s_battery_jump_on_charger_is_slewed, "…and a jump when the charger lands is walked, not taken"},
    {"batt-flat",         s_battery_really_flat_still_powers_off, "…and a really flat battery still does"},
    {"scrobble-opens",    s_scrobble_opens,          "the built-in scrobbler opens when it is alone"},
    {"scrobble-yields",   s_scrobble_yields,         "…and stands down while unknown321/scrobbler runs"},
    {"search-off",        s_search_off_by_default,   "library search stays off without the installer's flag"},
    {"search-on",         s_search_on_with_flag,     "…and turns on, once, when the flag is there"},
    {"dsp-reconcile",     s_dsp_reconcile_no_settings, "the DSP is reconciled even with no settings file"},
    {"vinyl-standard",    s_vinyl_standard,  "Vinyl ▸ Standard sends Sony's row 9, not 0 (all off)"},
    {"vinyl-turntable",   s_vinyl_turntable, "…Turntable sends row 11"},
    {"vinyl-arm",         s_vinyl_arm,       "…Arm Resonance sends row 10"},
    {"vinyl-noise",       s_vinyl_noise,     "…Surface Noise sends row 12"},
    {"direct-by-hand",    s_direct_without_source_direct, "Direct switches every effect off where Sony has no Source Direct"},
    {"direct-sony",       s_direct_with_source_direct, "…and uses Sony's bypass where there is one"},
    {"stock-backlight",   s_boot_to_stock_lights_the_panel, "Boot to stock gives Sony a lit panel back, also from Night"},
    {"stock-handback",    s_boot_to_stock_hands_the_eq_back, "Boot to stock gives Sony's EQ selector back to the six-band"},
    {"wake-on-touch",     s_wake_on_touch,           "a dark panel wakes on touch, without pressing anything"},
    {"tap-after-dark-touch", s_tap_after_dark_touch, "a touch in the dark does not cost the first tap after Power"},
    {"touch-gestures",    s_touch_gestures,          "a tap is a tap and a drag is a drag"},
    {"edge-back",         s_edge_back,               "a Back swipe needs no more travel than any other swipe"},
    {"swipe-taken-back",  s_swipe_taken_back,        "a swipe brought back before the lift does nothing: no tap, no queue, no Back"},
    {"slider-scroll",     s_scroll_from_a_slider,    "a scroll that starts on a slider scrolls the page"},
    {"button-codes",      s_button_codes,            "raw evdev codes decode to the right buttons"},
    {"volume-ramp",       s_volume_ramp,             "the rocker accelerates, stops on release, gives up when stuck"},
    {"library-changed",   s_library_changed,         "a database that changes underneath us is noticed and reloaded"},
    {"rapid-skip",        s_rapid_skip,              "skipping faster than PlayerService answers must not wedge the UI"},
    {"rapid-skip-touch",  s_rapid_skip_touch,        "the same burst from the glass, where the panel keeps streaming"},
    {"cue-skip",          s_cue_skip,                "▷/◁ inside a CUE file seek to its tracks instead of skipping"},
    {"hold-seek-tap",     s_hold_seek_tap,           "a tapped FF or REW skips once, on its release"},
    {"hold-seek-hold",    s_hold_seek_hold,          "a held one moves the bar and seeks once, screen off"},
    {"hold-seek-repeat",  s_hold_seek_repeat,        "the kernel's key repeats skip nothing and restart nothing"},
    {"hold-seek-fm",      s_hold_seek_fm,            "under FM the keys act on the press"},
    {"hold-seek-ends",    s_hold_seek_ends,          "Hold, or a key that never comes up, ends a hold quietly"},
    {"hold-seek-changed", s_hold_seek_song_changed,  "a song changing under a hold drops it"},
    {"update-check",      s_update_check,            "Check now asks GitHub with automatic checks off"},
    {"update-install",    s_update_install,          "an install fetches the offered release and looks for no other"},
    {"contents-orphan",   s_contents_orphan,         "/contents unmounted by something that is not us is taken back"},
    {"contents-ours",     s_contents_orphan_not_ours,"…but a session we started is left alone"},
    {"repeat-all",        s_repeat_all,              "a queue that runs out loops Cinder's context, once"},
    {"repeat-all-mid",    s_repeat_all_midtrack,     "…and a pause near the end of a middle track does not"},
    {"repeat-all-off",    s_repeat_all_off,          "…and with repeat off the end of a queue is the end"},
    {"stop-after",        s_stop_after,              "End of song pauses once, just before the end"},
    {"stop-after-mid",    s_stop_after_midsong,      "…a stalled position never runs on to the end"},
    {"stop-after-paused", s_stop_after_paused,       "…and a paused song is left alone"},
    {"clock-steps-back",  s_clock_steps_back,        "a wall clock stepping back (2038) still marks the boot good"},
    {"profile-route",     s_profile_follows_the_route, "a route change that switches the sound profile re-applies the chain"},
    {"profile-same",      s_profile_same_on_both_outputs, "…and one that does not still re-applies on disconnect (#43)"},
    {"ambient-alone",     s_ambient_alone,           "a soundscape with nothing playing: its level, and an honest route"},
    {"ambient-music",     s_ambient_over_music,      "…over music: the other level, and silent without the hook"},
    {"ambient-off",       s_ambient_off,             "…switched off: the line and the page follow"},
    {"zappin-preview",    s_zappin_preview,          "bounded SABI/fallback previews end without wrapping"},
    {"zappin-seek-failure", s_zappin_seek_failure_skips_candidate,
     "a rejected planned seek skips one candidate without reporting it as active"},
    {"zappin-end-play-restore", s_zappin_end_play_restores_queue_and_bookmark,
     "ordinary Play after End restores the full queue and old bookmark"},
    {"zappin-end-next-restore", s_zappin_end_next_restores_queue_before_transport,
     "ordinary Next after End restores the old queue and bookmark first"},
    {"zappin-end-prev-restore", s_zappin_end_prev_restores_queue_before_transport,
     "ordinary Prev after End restores the old queue and bookmark first"},
    {"zappin-end-next-restore-failure", s_zappin_end_next_restore_failure_keeps_preview_held,
     "failed queue restoration keeps the preview held and paused"},
    {"zappin-full-same-uri", s_zappin_full_same_uri_waits_for_live_zero,
     "same-URI Full waits for a real zero position before confirming"},
    {"zappin-normal-selection", s_zappin_explicit_selection_handoff_after_success,
     "explicit same-URI selection arms its fresh Listen only after success"},
    {"zappin-selection-failure", s_zappin_selection_failure_does_not_arm_handoff,
     "a failed explicit sequence does not release the preview hold"},
    {"zappin-selection-failure-play-retry", s_zappin_selection_failure_can_resume_old_queue,
     "failed explicit selection can recover the original queue and bookmark"},
    {"zappin-aba-stale-uri", s_zappin_aba_stale_uri_waits_for_reset_position,
     "an A/B/A stale URI callback cannot seek before the current request resets"},
    {"zappin-active-length-switch", s_zappin_active_length_switch_applies_to_future_candidate,
     "length changes affect the next candidate while the active sample keeps its captured bound"},
    {"zappin-pause-during-uri-wait", s_zappin_pause_during_uri_wait_stays_paused_after_confirmation,
     "a delayed matching URI confirms after Pause without resuming playback"},
    {"zappin-pause-resume", s_zappin_pause_resume_keeps_the_same_preview_sequence,
     "Pause and resume continue the same bounded preview sequence"},
    {"zappin-end-play-restore-failure", s_zappin_end_play_restore_failure_stays_paused,
     "failed Play restoration keeps the preview paused and held"},
    {"zappin-full-failure", s_zappin_full_failure_pauses_sample_and_keeps_retry_state,
     "failed Full pauses its sample and preserves the hold for retry"},
    {"zappin-full-failure-play-retry", s_zappin_full_failure_can_resume_normal_queue,
     "ordinary Play retries the saved queue after Full fails"},
    {"zappin-restore-seek-failure", s_zappin_restore_seek_failure_stays_paused_then_next_recovers,
     "failed bookmark seek pauses playback until a later transport retry succeeds"},
    {"zappin-timeout-full", s_zappin_handoff_timeout_full_releases_without_retry,
     "a timed-out Full handoff releases the hold; the next Play is ordinary"},
    {"zappin-timeout-restore", s_zappin_handoff_timeout_restore_releases_without_retry,
     "a timed-out restore releases the hold at the bookmark; nothing is resubmitted"},
    {"zappin-start-cancels-resume", s_zappin_start_cancels_pending_resume,
     "starting a preview drops a pending boot/FM/USB resume"},
    {"zappin-end-queue-change-play", s_zappin_end_queue_change_then_play_restores,
     "Play after End restores even after a queue action"},
    {"play-index-failure-no-preview", s_play_index_failure_without_preview_leaves_music,
     "without a preview a failed pick leaves the music alone"},
    {"resume-seek-failure-ignored", s_resume_seek_failure_is_ignored_without_preview,
     "an ordinary resume ignores a refused seek, as on main"},
    {"queue-edit-seamless", s_queue_edit_is_seamless_without_preview,
     "ordinary queue edits do not seek, resume, or arm preview handoff"},
    {"queue-edit-paused", s_paused_queue_edit_preserves_pause,
     "ordinary queue edits preserve a paused transport state"},
    {"resume-seek", s_resume_seek, "the first play after a boot starts at the saved place"},
    {"book-no-preview-poll", s_bookmark_selection_does_not_arm_preview_handoff,
     "ordinary book selection restores its bookmark without preview polling"},
    {"still-finger-hold", s_still_finger_is_a_hold, "a finger held still is a long press, a tap is not"},
    {nullptr, nullptr, nullptr},
};

int main(int argc, char** argv) {
    if (argc < 2) {
        std::printf("usage: %s <scenario>|list\n", argv[0]);
        for (const Scenario* s = kScenarios; s->name; ++s)
            std::printf("  %-18s %s\n", s->name, s->what);
        return 2;
    }
    if (!std::strcmp(argv[1], "list")) {
        for (const Scenario* s = kScenarios; s->name; ++s) std::printf("%s\n", s->name);
        return 0;
    }
    for (const Scenario* s = kScenarios; s->name; ++s) {
        if (std::strcmp(argv[1], s->name)) continue;
        g_scenario = s->name;
        std::printf("== %s — %s\n", s->name, s->what);
        cinder_harness_reset();
        cinder_harness_bt_reset();
        s->fn();
        if (g_fails && std::getenv("CINDER_HARNESS_TRACE")) cinder_harness_dump(0);
        std::printf("%s: %s\n", g_scenario, g_fails ? "FAILED" : g_skipped ? "skipped" : "passed");
        return g_fails ? 1 : g_skipped ? 77 : 0;
    }
    std::fprintf(stderr, "unknown scenario '%s'\n", argv[1]);
    return 2;
}
