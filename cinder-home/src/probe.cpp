// cinder-probe — standalone, ZERO-BOOT-RISK diagnostic.
//
// It runs ONLY the suspect cinder-home init calls (framebuffer open, library DB load,
// PlayerService connect, a render+poll loop) in ISOLATION — it does NOT do the easel/appmgr
// lifecycle, so it does NOT register as the Home app and CANNOT affect boot. The stock UI keeps
// running; the probe just briefly touches /dev/graphics/fb0 (cosmetic flicker) and connects to
// PlayerService as an extra client. Every call is watchdog-bounded: on a hang it logs the exact
// PC + backtrace + maps and exits, so we learn precisely which call blocks WITHOUT a flash.
//
// Run it from a shell on the device, e.g. over adb (/tmp is the only writable exec mount —
// /data and /contents are noexec; toolbox chmod needs octal):
//   adb push cinder-home/dist/dev/cinder-probe /tmp/cinder-probe
//   adb shell 'chmod 755 /tmp/cinder-probe && \
//     LD_LIBRARY_PATH=/system/vendor/sony/lib:/system/vendor/cinder/lib:/system/lib \
//     /tmp/cinder-probe'
// Watch the printed trace: the LAST line before it stops is the call that hangs.
#include "cinder.h"
#include "cinder_audio.h"
#include "cinder_analyzer.h"
#include "cinder_tuner.h"
#include "cinder_storage.h"
#include "cinder_codec.h"
#include "cinder_sound_settings.h"
#include "discover.h"
#include <cstdio>
#include <cstdlib>
#include <csignal>
#include <cstring>
// uintptr_t, used in seven places to turn a listener's address into the `unsigned` handle
// RemoveListener wants. It compiled only because the device toolchain's headers happened to pull
// stdint in transitively — a header reorder or a toolchain bump would have broken the build with
// no source change. Found 2026-08-23 by the first host syntax check this file has ever had
// (tools/host_syntax_check.sh); main.cpp already had the include.
#include <cstdint>
#include <string>
#include <vector>
#include <ucontext.h>
#include <unistd.h>
#include <poll.h>
#include <fcntl.h>
#include <dirent.h>
#include <sys/ioctl.h>
#include <dlfcn.h>   // --btinfo checks the same lazy dlopen(libasound) the LDAC bridge relies on
#include <execinfo.h>
#include <initializer_list>
#include <pthread.h>
#include <functional>
#include <cerrno>
#include <stddef.h>
#include <sys/stat.h>
#include <sys/time.h>
#include <sys/socket.h>
#include <sys/un.h>
#include <alsa/asoundlib.h>
#include <linux/videodev2.h>
#include <sys/ioctl.h>
#include <cmath>   // --btopen tone: a sine is the only way to hear whether the PCM really arrived

static void clog_(const char* m) { std::fprintf(stderr, "[cinder-probe] %s\n", m); std::fflush(stderr); }

// ── pst::core::Framework (libpstcore.so) — the missing event loop ────────────────────────────
// Hypothesis under test (2026-07-27): every PlayerService call returns UNINITIALISED STACK
// (Connect rc=0xb6xxxxxx, IsConnected true-from-garbage, SetTrackSequence "99") and the service
// side logs NOTHING to /dev/log/main — so the binder transaction never completes. Sony's client
// proxies are async: the reply is delivered by pst::core::Framework's event looper, which for a
// Qt app libeaselqt pumps and which NOTHING in Cinder pumps (main.cpp:229 documents the dead
// pump but never linked it to the dead IPC). If that is the cause, driving Framework::Pump()
// makes the out-params fill in.
// Declared by hand (no SDK headers) purely to link against the device .so — return types are
// absent from the Itanium mangling, so only the names/params below have to match:
//   _ZN3pst4core9Framework12GetReferenceEv   _ZN3pst4core9Framework4PumpEb
//   _ZN3pst4core9Framework18GetBinderLastErrorEv
// GetReference() is a static Meyers singleton; StartForApplication is a NON-static member —
// easel::Framework's ctor (libeaselcore @0x5c18..0x5c46) does exactly
// `GetReference().StartForApplication(job, /*bool*/ true)`, r0 = the singleton. That call is
// how cinder-home's own Framework comes up today (ApplicationBase::run -> easel::Framework).
namespace pst { namespace core {
class Framework {
public:
    static Framework& GetReference();
    static int  GetBinderLastError();
    int  StartForApplication(std::function<void()> job, bool flag);
    void StopForApplication();
    bool Pump(bool short_timeout);
};
} }

static volatile bool g_pump_run = false;
static volatile unsigned g_pump_ticks = 0;
static void* pump_thread(void* fwp) {
    pst::core::Framework* fw = static_cast<pst::core::Framework*>(fwp);
    // YIELD BETWEEN PUMPS. This was a bare spin — `while (run) { Pump(true); }` — which pegs a core
    // for as long as the probe lives. Invisible on a two-second read; audible the moment a probe
    // mode HOLDS, because SoundServiceFw wants ~34% of a core while playing and a spinning thread
    // starves it. Reported 2026-08-17 as "very stuttery" during a 25 s VPT hold. Same shape as the
    // render-loop poll storm measured in docs/DEVICE_TESTS.md section 7, in a different process.
    //
    // 2 ms is 500 pumps a second — orders of magnitude more than any IPC reply needs, and it takes
    // the thread from 100% of a core to nothing measurable.
    while (g_pump_run) { fw->Pump(true); ++g_pump_ticks; usleep(2000); }
    return nullptr;
}

static int  g_pump_argc = 0;
static char** g_pump_argv = nullptr;
static void pump_job();      // the actual play test, run once the framework is up (below)
static void pump_finish() { std::fprintf(stderr, "[cinder-probe] pump: finish-job fired\n"); }

static void dump_maps() {
    FILE* f = std::fopen("/proc/self/maps", "r");
    if (!f) return;
    char line[512];
    std::fprintf(stderr, "--- /proc/self/maps (exec regions) ---\n");
    while (std::fgets(line, sizeof line, f))
        if (std::strstr(line, "r-xp")) std::fprintf(stderr, "%s", line);
    std::fclose(f);
    std::fflush(stderr);
}

// A mode that holds something in a Sony service the service will not free when this process dies
// (--sstrack: its sound-service track blocks all music until a reboot) puts the release here.
static void (*g_crash_cleanup)() = nullptr;

static void crash_handler(int sig, siginfo_t* si, void* uc_) {
    unsigned long pc = 0, lr = 0;
#if defined(__arm__)
    ucontext_t* uc = static_cast<ucontext_t*>(uc_);
    pc = uc->uc_mcontext.arm_pc; lr = uc->uc_mcontext.arm_lr;
#else
    (void)uc_;   // only the ARM mcontext has a PC/LR to read; host builds still take the param
#endif
    std::fprintf(stderr, "[cinder-probe] *** %s : PC=0x%08lx LR=0x%08lx addr=%p ***\n",
                 (sig == SIGALRM ? "WATCHDOG (this call HUNG — this is the culprit)" : "FATAL SIGNAL"),
                 pc, lr, si ? si->si_addr : (void*)0);
    void* bt[24];
    int n = backtrace(bt, 24);
    std::fprintf(stderr, "--- backtrace (%d frames) ---\n", n);
    backtrace_symbols_fd(bt, n, 2);
    std::fflush(stderr);
    dump_maps();
    if (void (*c)() = g_crash_cleanup) {
        g_crash_cleanup = nullptr;   // once: a crash inside the cleanup must not loop
        std::fprintf(stderr, "[cinder-probe] crash cleanup …\n");
        c();
        std::fprintf(stderr, "[cinder-probe] crash cleanup done\n");
    }
    _exit(42);
}

static void install_diagnostics() {
    struct sigaction sa; std::memset(&sa, 0, sizeof sa);
    sa.sa_sigaction = crash_handler; sa.sa_flags = SA_SIGINFO;
    sigemptyset(&sa.sa_mask);
    for (int s : {SIGSEGV, SIGBUS, SIGABRT, SIGILL, SIGFPE, SIGALRM}) sigaction(s, &sa, nullptr);
}

static void wd_arm(unsigned sec) { alarm(sec); }
static void wd_disarm() { alarm(0); }

// The opening most service modes share: crash diagnostics, the pst framework started under a 15 s
// watchdog, and its pump thread running before the first call (see reference: pst IPC pump).
static pst::core::Framework& start_probe_framework() {
    install_diagnostics();
    pst::core::Framework& fw = pst::core::Framework::GetReference();
    wd_arm(15);
    fw.StartForApplication(std::function<void()>(&pump_finish), true);
    wd_disarm();
    g_pump_run = true;
    pthread_t pt;
    pthread_create(&pt, nullptr, pump_thread, &fw);
    for (int i = 0; i < 50 && g_pump_ticks == 0; i++) usleep(10000);
    return fw;
}

// --analyzer [mode]: validate Sony's AudioAnalyzerService spectrum path in ISOLATION before it is
// ever enabled in the boot shell. Connects, starts the stream, and reports whether frames flow +
// the raw band values (so spectrum::from_bands can be calibrated). Play audio while running this.
// `mode` defaults to 1 (SPECTRUM); pass 0 to try LEVEL if SPECTRUM yields no frames.
static int g_an_mode = 1;

#include "probe_viz_transport.h"   // analyzer, vizlab, transport, repeatsweep

#include "probe_ldac.h"   // --ldac, --btopen

#include "probe_bt_info.h"   // --btinfo, --fontchain, NFC, BT scan and receiver probes

#include "probe_link_usb.h"   // --btlink, USB gadget and FuncMode probes

#include "probe_panel_volume.h"   // panel power, BT volume, EQ/DSEE/AVLS meters, --btconnect

#include "probe_sound.h"   // --eq and the sound-chain probes
#include "probe_fm.h"   // FM and tuner probes

#include "probe_dac_scan.h"   // --bt, --dac, --scan and the device probes after them

int main(int argc, char** argv) {
    if (argc > 3 && std::strcmp(argv[1], "--a2dp-listen") == 0) return a2dp_listen(argv[2], std::atoi(argv[3]));
    if (argc > 1 && std::strcmp(argv[1], "--scan") == 0) {
        // FLAT KEYWORD PARSE. Every argument after --scan is independent, so a config candidate and
        // a scan can be given in one line without the two branches disagreeing about which
        // positional slot means what. Bare `--scan` still inspects and scans NOTHING.
        for (int i = 2; i < argc; ++i) {
            if      (std::strcmp(argv[i], "go") == 0)        g_scan_mode = 1;
            else if (std::strcmp(argv[i], "nolisten") == 0)  g_scan_listen = false;
            else if (std::strcmp(argv[i], "file") == 0 && i + 1 < argc) {
                g_scan_mode = 2; g_scan_path = argv[++i];
            }
            else if (std::strncmp(argv[i], "lang=", 5) == 0) g_scan_lang = std::atoi(argv[i] + 5);
            else if (std::strncmp(argv[i], "secs=", 5) == 0) g_scan_secs = std::atoi(argv[i] + 5);
            else if (std::strncmp(argv[i], "a=", 2) == 0)    { g_cfg_a = argv[i] + 2; g_cfg_set = true; }
            else if (std::strncmp(argv[i], "b=", 2) == 0)    { g_cfg_b = argv[i] + 2; g_cfg_set = true; }
            else if (std::strncmp(argv[i], "c=", 2) == 0)    { g_cfg_c = argv[i] + 2; g_cfg_set = true; }
            else if (std::strncmp(argv[i], "dirs=", 5) == 0) { g_cfg_dirs = argv[i] + 5; g_cfg_set = true; }
            else std::fprintf(stderr, "[cinder-probe] scan: ignoring unrecognised argument \"%s\" "
                              "(use go, file <path>, lang=N, secs=N, nolisten, a= b= c= dirs=)\n",
                              argv[i]);
        }
        if (g_scan_secs <= 0) g_scan_secs = 120;
        return scan_probe();
    }
    if (argc > 1 && std::strcmp(argv[1], "--dac") == 0) {
        return dac_probe(argc > 2 && std::strcmp(argv[2], "stop") == 0);
    }
    if (argc > 1 && std::strcmp(argv[1], "--bt") == 0) {
        return bt_probe(argc > 2 && std::strcmp(argv[2], "off") == 0,
                        argc > 2 && std::strcmp(argv[2], "cycle") == 0);
    }
    if (argc > 1 && std::strcmp(argv[1], "--eqsel") == 0) {
        return eqsel_probe(argc > 2 ? std::atoi(argv[2]) : -1,
                           argc > 3 ? std::atoi(argv[3]) : 30);
    }
    if (argc > 1 && std::strcmp(argv[1], "--fx") == 0) {
        return fx_probe();
    }
    if (argc > 1 && std::strcmp(argv[1], "--sstrack") == 0) {
        return sstrack_probe(argc > 2 ? std::atoi(argv[2]) : 5, argc > 3 ? std::atoi(argv[3]) : 440, nullptr);
    }
    if (argc > 2 && std::strcmp(argv[1], "--sstflac") == 0) {
        return sstrack_probe(argc > 3 ? std::atoi(argv[3]) : 30, 0, argv[2], argc > 4 ? std::atoi(argv[4]) : 0);
    }
    if (argc > 1 && std::strcmp(argv[1], "--tone") == 0) {
        return tone_probe();
    }
    if (argc > 1 && std::strcmp(argv[1], "--dsdnative") == 0) {
        return dsdnative_probe(argc > 2 ? argv[2] : "read");
    }
    if (argc > 1 && std::strcmp(argv[1], "--soundsettings") == 0) {
        return soundsettings_probe();
    }
    if (argc > 1 && std::strcmp(argv[1], "--seqtime") == 0) {
        if (argc < 3) { clog_("seqtime: need a playable URI/path"); return 1; }
        return seqtime_probe(argv[2]);
    }
// --fm regmon [from_kHz] : exercise the SHIPPING code path — cinder_tuner_hw / _signal / _scan /
// _seek, i.e. exactly what the FM screen calls, rather than probe-local re-implementations.
//
// This is the on-device test for the register route: it needs /proc/regmon/Si4708icx readable, so
// run cinder-fm (or be root) first. Everything it calls degrades to the audio routes when that is
// missing, which is itself worth seeing.
    if (argc > 1 && std::strcmp(argv[1], "--fm") == 0) {
        // --fm                sweep the band, muted
        // --fm play           sweep with the tuner streaming
        // --fm tune <kHz> [s] hold ONE station so its audio can be captured/heard
        if (argc > 3 && std::strcmp(argv[2], "scan") == 0)
            return fm_scan(std::atoi(argv[3]), argc > 4 ? std::atoi(argv[4]) : 108000);
        if (argc > 2 && std::strcmp(argv[2], "i2c") == 0)
            return fm_i2c();
        if (argc > 2 && std::strcmp(argv[2], "regmon") == 0)
            return fm_regmon();
        if (argc > 2 && std::strcmp(argv[2], "btcap") == 0)
            return fm_btcap(argc > 3 ? std::atoi(argv[3]) : 98300);
        if (argc > 2 && std::strcmp(argv[2], "v4l2scan") == 0)
            return fm_v4l2scan(argc > 3 ? std::atoi(argv[3]) : 87500,
                               argc > 4 ? std::atoi(argv[4]) : 108000,
                               argc > 5 ? std::atoi(argv[5]) : 30,
                               argc > 6 && std::strcmp(argv[6], "power") == 0);
        if (argc > 2 && std::strcmp(argv[2], "v4l2") == 0)
            return fm_v4l2(argc > 3 ? std::atoi(argv[3]) : 97300,
                           argc > 4 ? std::atoi(argv[4]) : 104300);
        if (argc > 2 && std::strcmp(argv[2], "autotune") == 0)
            return fm_autotune(argc > 3 ? std::atoi(argv[3]) : 90000);
        if (argc > 2 && std::strcmp(argv[2], "seek") == 0)
            return fm_seek(argc > 3 ? std::atoi(argv[3]) : 87500);
        if (argc > 5 && std::strcmp(argv[2], "audioscan") == 0)
            return fm_audioscan(std::atoi(argv[3]), std::atoi(argv[4]), std::atoi(argv[5]));
        if (argc > 3 && std::strcmp(argv[2], "tune") == 0)
            return fm_tune(std::atoi(argv[3]), argc > 4 ? std::atoi(argv[4]) : 20,
                           argc > 5 ? argv[5] : "music");
        return fm_probe(argc > 2 && std::strcmp(argv[2], "play") == 0);
    }
    if (argc > 1 && std::strcmp(argv[1], "--tonefreq") == 0) {
        return tonefreq_probe();
    }
    if (argc > 1 && std::strcmp(argv[1], "--userpreset") == 0) {
        return userpreset_probe(argc > 2 && std::strcmp(argv[2], "--write") == 0);
    }
    if (argc > 1 && std::strcmp(argv[1], "--fxtime") == 0) {
        return fxtime_probe();
    }
    if (argc > 1 && std::strcmp(argv[1], "--eq6custom") == 0) {
        return eq6custom_probe();
    }
    if (argc > 5 && std::strcmp(argv[1], "--eq10alt") == 0) {
        return eq10alt_probe(std::atoi(argv[2]), std::atoi(argv[3]), std::atoi(argv[4]), std::atoi(argv[5]));
    }
    if (argc > 1 && std::strcmp(argv[1], "--eq6read") == 0) {
        return eq6read_probe();
    }
    if (argc > 1 && std::strcmp(argv[1], "--eq6reset") == 0) {
        return eq6reset_probe(argc > 2 ? std::atoi(argv[2]) : 0);
    }
    if (argc > 2 && std::strcmp(argv[1], "--clearbass") == 0) {
        return clearbass_probe(std::atoi(argv[2]), argc > 3 ? std::atoi(argv[3]) : 20,
                               argc > 4 ? std::atoi(argv[4]) : -1, argc > 5 ? std::atoi(argv[5]) : 0);
    }
    if (argc > 1 && std::strcmp(argv[1], "--inpath") == 0) {
        return inpath_probe(argc > 2 ? std::atoi(argv[2]) : 2);
    }
    if (argc > 1 && std::strcmp(argv[1], "--vpt") == 0) {
        // --vpt            sweep every value, report the read-back, restore
        // --vpt <n> [secs]  HOLD mode n so it can be listened to (default 30 s)
        return vpt_probe(argc > 2 ? std::atoi(argv[2]) : -1,
                         argc > 3 ? std::atoi(argv[3]) : 30);
    }
    if (argc > 1 && std::strcmp(argv[1], "--eq") == 0) {
        return eq_probe();
    }
    if (argc > 1 && std::strcmp(argv[1], "--ldac") == 0) {
        return ldac_probe();
    }
    if (argc > 1 && std::strcmp(argv[1], "--btopen") == 0) {
        // --btopen [silence] [rate] [chans]. The default sends the handshake and nothing else;
        // "silence" is the explicit opt-in to writing PCM, and only after the accept gate passes.
        bool sil  = argc > 2 && std::strcmp(argv[2], "silence") == 0;
        bool tone = argc > 2 && std::strcmp(argv[2], "tone") == 0;
        unsigned rate  = argc > 3 ? (unsigned)std::atoi(argv[3]) : 44100u;
        unsigned chans = argc > 4 ? (unsigned)std::atoi(argv[4]) : 2u;
        unsigned secs  = argc > 5 ? (unsigned)std::atoi(argv[5]) : 3u;
        return btopen_probe(sil, tone, rate, chans, secs);
    }
    if (argc > 1 && std::strcmp(argv[1], "--fontchain") == 0) {
        return fontchain_probe(argc, argv);
    }
    if (argc > 1 && std::strcmp(argv[1], "--btinfo") == 0) {
        return btinfo_probe();
    }
    if (argc > 1 && std::strcmp(argv[1], "--nfctap") == 0) {
        return nfctap_probe(argc > 2 ? std::atoi(argv[2]) : 45);
    }
    if (argc > 1 && std::strcmp(argv[1], "--btlink") == 0) {
        // --btlink status | last [secs] | wait [secs] [keep] | retry on|off [interval] [count]
        //         | hci on|off | rssi [secs] | drop
        // An ADDRESSED connect is --btconnect <row>; this covers the calls that one does not make.
        const char* sub = argc > 2 ? argv[2] : "status";
        const char* a1  = argc > 3 ? argv[3] : nullptr;
        int a2 = argc > 4 ? std::atoi(argv[4]) : 0;
        int a3 = argc > 5 ? std::atoi(argv[5]) : 0;
        bool keep = false;
        for (int i = 3; i < argc; i++) if (std::strcmp(argv[i], "keep") == 0) keep = true;
        // "--btlink wait 45" and "--btlink rssi 20" put their seconds in argv[3], where the
        // on/off subcommands put a word; accept both without a second parser.
        if ((std::strcmp(sub, "wait") == 0 || std::strcmp(sub, "rssi") == 0 ||
             std::strcmp(sub, "last") == 0) && a1 && a2 == 0) a2 = std::atoi(a1);
        return btlink_probe(sub, a1, a2, a3, keep);
    }
    if (argc > 1 && std::strcmp(argv[1], "--uaccap") == 0) {
        return uaccap_probe(argc > 2 ? std::atoi(argv[2]) : 15,
                            argc > 3 ? std::atoi(argv[3]) : 0);
    }
    if (argc > 1 && std::strcmp(argv[1], "--uacgate") == 0) {
        // --uacgate [secs] [delay] [engage]  — engage=1 switches to Uac itself (restore child armed).
        return uacgate_probe(argc > 2 ? std::atoi(argv[2]) : 30,
                             argc > 3 ? std::atoi(argv[3]) : 0,
                             argc > 4 ? std::atoi(argv[4]) : 0);
    }
    if (argc > 1 && std::strcmp(argv[1], "--funcmode") == 0) {
        // --funcmode                      read-only: print FuncMode + connmgr + gadget. Safe.
        // --funcmode <n> [restore] [watch] EnterFuncMode(n), watch, then back to MediaPlay.
        //   n: 0 MediaPlay  1 UsbDac  2 A2dpSink  3 Fm  4 DirectRec  5 Dmr  6 Dms  7 Initial
        return funcmode_probe(argc > 2 ? std::atoi(argv[2]) : -1,
                              argc > 3 ? std::atoi(argv[3]) : 0,
                              argc > 4 ? std::atoi(argv[4]) : 0);
    }
    if (argc > 1 && std::strcmp(argv[1], "--usbdt") == 0) {
        // The raw switch, nothing else: --usbdt uac|msc|adb [restore_secs]. Read-only with no arg.
        unsigned want = 0;
        if (argc > 2 && std::strcmp(argv[2], "uac") == 0) want = USBDT_UAC;
        else if (argc > 2 && std::strcmp(argv[2], "msc") == 0) want = USBDT_MSC;
        else if (argc > 2 && std::strcmp(argv[2], "adb") == 0) want = USBDT_ADB;
        start_probe_framework();
        usbmgr_dump_gadget();
        if (want == 0) {
            clog_("usbdt: read-only. Re-run as --usbdt uac|msc|adb [restore_secs] to switch through "
                  "UsbDeviceConnectionService — the owner that also attaches the MSC medium and "
                  "fires the connect event the audio service waits on.");
            g_pump_run = false;
            std::fflush(nullptr);
            _exit(0);
        }
        int restore = argc > 3 ? std::atoi(argv[3]) : 90;
        if (restore > 0) {
            pid_t kid = fork();
            if (kid == 0) {
                signal(SIGHUP, SIG_IGN);
                signal(SIGINT, SIG_IGN);
                signal(SIGTERM, SIG_IGN);
                setsid();
                sleep((unsigned)restore);
                pst::core::Framework& cfw = pst::core::Framework::GetReference();
                cfw.StartForApplication(std::function<void()>(&pump_finish), true);
                usbdt_set(USBDT_ADB);
                _exit(0);
            }
            std::fprintf(stderr, "[cinder-probe] usbdt: restore child pid=%d armed — "
                                 "SetDeviceType(Adb) in %ds\n", (int)kid, restore);
        }
        usbdt_set(want);
        sleep(3);
        usbmgr_dump_gadget();
        g_pump_run = false;
        std::fflush(nullptr);
        _exit(0);
    }
    if (argc > 1 && std::strcmp(argv[1], "--usbmgr") == 0) {
        // No arg = READ-ONLY (always safe). "uac"/"msc" switch through the service and arm a
        // restore child; the optional third arg is how long before it puts the old function back.
        unsigned want = 0;
        if (argc > 2 && std::strcmp(argv[2], "uac") == 0) want = USBFN_UAC;
        else if (argc > 2 && std::strcmp(argv[2], "msc") == 0) want = USBFN_MSC;
        return usbmgr_probe(want, argc > 3 ? std::atoi(argv[3]) : 60);
    }
    if (argc > 1 && std::strcmp(argv[1], "--codec") == 0) {
        // No verb = READ-ONLY. "sleep" = standby (reversible; the audio path wakes it on PCM open).
        return codec_probe(argc > 2 ? argv[2] : nullptr);
    }
    if (argc > 1 && std::strcmp(argv[1], "--gain") == 0) {
        // No verb = READ-ONLY. "high" raises the S-Master SE output gain and is interlocked on an
        // empty jack unless a third arg "force" is given; "normal" restores Sony's shipped value
        // and is never interlocked.
        return gain_probe(argc > 2 ? argv[2] : nullptr,
                          argc > 3 && std::strcmp(argv[3], "force") == 0);
    }
    if (argc > 1 && std::strcmp(argv[1], "--volcurve") == 0) {
        // Sweeps the volume and reads the analogue attenuator back; restores the original level.
        // Optional step size (default 10), optional "force" to sweep with the jack occupied.
        return volcurve_probe(argc > 2 ? std::atoi(argv[2]) : 10,
                              (argc > 3 && std::strcmp(argv[3], "force") == 0) ||
                              (argc > 2 && std::strcmp(argv[2], "force") == 0));
    }
    if (argc > 1 && std::strcmp(argv[1], "--pm") == 0) {
        // Read-only post-mortem of the last suspend. Writes nothing, suspends nothing.
        return pm_probe();
    }
    if (argc > 1 && std::strcmp(argv[1], "--storage") == 0) {
        // No verb = READ-ONLY. "off" is the fix for the card-vanishes-on-USB bug; "on" restores
        // stock; "mount" brings External0 back without waiting for a cable event.
        return storage_probe(argc > 2 ? argv[2] : nullptr);
    }
    if (argc > 1 && std::strcmp(argv[1], "--btvollisten") == 0) {
        return btvollisten_probe(argc > 2 ? std::atoi(argv[2]) : 12);
    }
    if (argc > 1 && std::strcmp(argv[1], "--btvolslot") == 0) {
        return btvolslot_probe(argc > 2 ? std::atoi(argv[2]) : 34,
                               argc > 3 ? std::atoi(argv[3]) : 40);
    }
    if (argc > 1 && std::strcmp(argv[1], "--dseemeter") == 0) {
        // Does DSEE HX/AI actually move the spectrum? Play a LOSSY file first — on lossless input
        // there is nothing above the cutoff to restore and a null result would mean nothing.
        return dseemeter_probe();
    }
    if (argc > 1 && std::strcmp(argv[1], "--avls") == 0) {
        // Sony's volume limiter: is it featured on this model, and what does it cap at?
        // Read-only by default. `--avls set <n>` additionally moves the volume through Sony's own
        // setter to prove whether the threshold is a cap or an echo, and restores it after.
        // See analysis/RE_volume_service.md.
        if (argc > 3 && std::strcmp(argv[2], "set") == 0) g_avls_set = std::atoi(argv[3]);
        if (argc > 2 && std::strcmp(argv[2], "enforce") == 0) g_avls_enforce = true;
        return avls_probe();
    }
    if (argc > 1 && std::strcmp(argv[1], "--eqmeter") == 0) {
        // Is the EQ in the audio path, and does it move the level by the dB it claims? Play music
        // (over the route you care about) first.
        return eqmeter_probe();
    }
    if (argc > 1 && std::strcmp(argv[1], "--btvolabs") == 0) {
        // Does the CONNECTED sink honour absolute volume, and what is its relative step? Connect
        // headphones and play something first.
        return btvolabs_probe();
    }
    if (argc > 1 && std::strcmp(argv[1], "--btvol") == 0) {
        // No arg = sweep 20/60/100/40 absolute then three relative ups. An arg = that level once.
        return btvol_probe(argc > 2 ? std::atoi(argv[2]) : -1);
    }
    if (argc > 1 && std::strcmp(argv[1], "--pollnodes") == 0) {
        return pollnodes_probe(argc > 2 ? std::atoi(argv[2]) : 10);
    }
    if (argc > 1 && std::strcmp(argv[1], "--disp") == 0) {
        return disp_probe(0);   // read-only
    }
    if (argc > 1 && std::strcmp(argv[1], "--displight") == 0) {
        // --displight <level> [restore_secs]  — backlight only; LCD + touch stay valid.
        return displight_probe(argc > 2 ? (unsigned)std::strtoul(argv[2], nullptr, 10) : 0u,
                               argc > 3 ? std::atoi(argv[3]) : 20);
    }
    if (argc > 1 && std::strcmp(argv[1], "--dispoff") == 0) {
        // Seconds to hold the panel powered down (default 20). Arms a restore child first.
        return disp_probe(argc > 2 ? std::atoi(argv[2]) : 20);
    }
    if (argc > 1 && std::strcmp(argv[1], "--btrx") == 0) {
        // --btrx [secs] [fm]: `fm` also holds FuncMode 2 (A2dpSink) for the run.
        return btrx_probe(argc > 2 ? std::atoi(argv[2]) : 40,
                          argc > 3 && std::strcmp(argv[3], "fm") == 0);
    }
    if (argc > 1 && std::strcmp(argv[1], "--btscan") == 0) {
        // Seconds to scan (default 20). Powers the radio up if needed and restores it.
        return btscan_probe(argc > 2 ? std::atoi(argv[2]) : 20);
    }
    if (argc > 1 && std::strcmp(argv[1], "--nfc") == 0) {
        // Seconds to wait for a tap (default 30).
        return nfc_probe(argc > 2 ? std::atoi(argv[2]) : 30,
                         argc > 3 ? (unsigned)std::atoi(argv[3]) : 0);
    }
    if (argc > 1 && std::strcmp(argv[1], "--btwho") == 0) {
        return btwho_probe();   // read-only; safe to run while audio is playing
    }
    if (argc > 1 && std::strcmp(argv[1], "--btconnect") == 0) {
        // Row index into the paired list (default 0). Run --btinfo first to see the rows.
        return btconnect_probe(argc > 2 ? std::atoi(argv[2]) : 0);
    }
    if (argc > 1 && std::strcmp(argv[1], "--analyzer") == 0) {
        int mode = argc > 2 ? std::atoi(argv[2]) : 1;
        return analyzer_probe(mode);
    }
    if (argc > 1 && std::strcmp(argv[1], "--vizlab") == 0) {
        // Measures the analyzer: band ceiling, Q, detector window, emit rate, and whether the
        // passband table can be swapped on a live stream. Play music first.
        return vizlab_probe();
    }
    if (argc > 1 && std::strcmp(argv[1], "--discover") == 0) {
        // One-shot read-only device discovery → a report file you pull back. Inits PlayerService so
        // the PlayStatus byte dump works (play a track first), then captures everything + the keymap.
        const char* path = argc > 2 ? argv[2] : "/contents/cinder_discovery.txt";
        install_diagnostics();
        // The PlayStatus dump needs a LIVE PlayerService connection, and that needs the framework
        // pumped — same reason --pump exists and --play does not work. Without this the Connect
        // reply is never dispatched, every out-param stays uninitialised, and the dump comes back
        // all zeros. That was read for months as "nothing was playing"; it was never connected.
        clog_("discover: Framework::StartForApplication + Pump() (the dump needs a live link) …");
        pst::core::Framework& fw = pst::core::Framework::GetReference();
        int sr = fw.StartForApplication(std::function<void()>(&pump_finish), true);
        std::fprintf(stderr, "[cinder-probe] discover: StartForApplication returned %d\n", sr);
        g_pump_run = true;
        pthread_t pth;
        if (pthread_create(&pth, nullptr, pump_thread, &fw) != 0)
            clog_("discover: pump pthread_create FAILED — the PlayStatus dump will be zeros");
        usleep(300000);
        clog_("discover: connecting PlayerService (for the PlayStatus dump) …");
        // Own controller name: cinder-home is normally running and holds "cinder".
        wd_arm(12); int ai = cinder_audio_init("cinderdisc"); wd_disarm();
        int dwait = 0;
        while (!cinder_audio_is_connected() && dwait < 50) { usleep(100000); ++dwait; }
        std::fprintf(stderr, "[cinder-probe] discover: audio_init=%d IsConnected=%d after %d ms\n",
                     ai, cinder_audio_is_connected(), dwait * 100);
        // PlayStatus is PER-CONTROLLER: it reports what THIS client's controller was told to play,
        // not what the device is playing. Running a separate player alongside (--pump in another
        // shell, or the Home app) therefore dumps 128 zero bytes no matter how healthy the link is
        // — which is exactly what every dump before 2026-08-25 recorded. To get real bytes this
        // process has to own the playback, so take the media paths here and start them ourselves.
        //   --discover [report-path] [media paths…]
        if (argc > 3 && ai == 0) {
            wd_arm(8); cinder_audio_close_player(); wd_disarm();
            wd_arm(15);
            int dpr = cinder_audio_play_tracks(
                const_cast<const char* const*>(argv + 3), argc - 3, 0);
            wd_disarm();
            int dcur = -1, dtot = -1;
            sleep(2);                       // let the graph reach Play before the bytes are read
            cinder_audio_position(&dcur, &dtot);
            std::fprintf(stderr, "[cinder-probe] discover: play_tracks=%d pos=%d/%d\n",
                         dpr, dcur, dtot);
        } else if (argc <= 3) {
            clog_("discover: no media paths given — PlayStatus will be zeros. Pass them after the "
                  "report path: --discover /contents/cinder_discovery.txt /contents/MUSIC/…flac");
        }
        clog_("discover: capturing (amixer/asound/sysfs/usb/input + PlayStatus + 12s keymap) …");
        wd_arm(40);
        cinder_run_discovery(path, 1, 1);
        wd_disarm();
        std::fprintf(stderr, "[cinder-probe] discover: DONE — report at %s (pull it back)\n", path);
        // _exit, not return — see --tone/--fx: the pump thread is still inside libpstcore, and
        // unwinding through static destructors while it runs faults in the BT/effect libs.
        g_pump_run = false;
        std::fflush(nullptr);
        _exit(0);
    }
    if (argc > 1 && std::strcmp(argv[1], "--requeue") == 0) {
        // DOES RE-ISSUING SetTrackSequence INTERRUPT THE CURRENT TRACK?
        //
        // This decides whether an Apple-style "Play Next" is even buildable. Cinder hands
        // PlayerService one NodeTrackSequence; inserting a track after the current one means
        // building a NEW sequence and calling SetTrackSequence again while audio is running. If
        // that restarts or stops the track, Play Next would stutter playback every single time and
        // the feature has to be designed completely differently (queue the insert until the track
        // ends, say). Better to know before designing than after.
        //
        // Method: play A, let it settle, sample the position; re-issue a sequence with an extra
        // track inserted after A, starting at the SAME index; sample again. A position that keeps
        // climbing means the re-issue was transparent.
        if (argc < 4) { clog_("requeue: need <playing-path> <insert-path>"); return 1; }
        g_pump_argc = argc; g_pump_argv = argv;
        install_diagnostics();
        pst::core::Framework& fw = pst::core::Framework::GetReference();
        int sr = fw.StartForApplication(std::function<void()>(&pump_finish), true);
        std::fprintf(stderr, "[cinder-probe] requeue: StartForApplication=%d\n", sr);
        g_pump_run = true;
        pthread_t th;
        if (pthread_create(&th, nullptr, pump_thread, &fw) != 0) { clog_("requeue: thread failed"); return 1; }
        usleep(300000);
        wd_arm(12); cinder_audio_init("cinderprobe"); wd_disarm();
        for (int i = 0; i < 50 && !cinder_audio_is_connected(); ++i) usleep(100000);
        wd_arm(8); cinder_audio_close_player(); wd_disarm();

        const char* first[1] = { argv[2] };
        wd_arm(15);
        int pr = cinder_audio_play_tracks(first, 1, 0);
        wd_disarm();
        std::fprintf(stderr, "[cinder-probe] requeue: initial play_tracks=%d\n", pr);
        int cur = -1, tot = -1;
        for (int i = 0; i < 16; ++i) { usleep(500000); cinder_audio_position(&cur, &tot); }
        std::fprintf(stderr, "[cinder-probe] requeue: BEFORE pos=%d/%d playing=%d\n",
                     cur, tot, cinder_audio_is_playing());
        int before = cur;

        // Re-issue: same first track, one inserted behind it. start index stays 0.
        const char* both[2] = { argv[2], argv[3] };
        wd_arm(15);
        int rr = cinder_audio_play_tracks(both, 2, 0);
        wd_disarm();
        std::fprintf(stderr, "[cinder-probe] requeue: re-issue play_tracks=%d\n", rr);
        for (int i = 0; i < 6; ++i) {
            usleep(500000);
            cinder_audio_position(&cur, &tot);
            std::fprintf(stderr, "[cinder-probe] requeue: +%.1fs pos=%d/%d playing=%d\n",
                         (i + 1) * 0.5, cur, tot, cinder_audio_is_playing());
        }
        std::fprintf(stderr,
            "[cinder-probe] requeue: VERDICT %s (before=%d after=%d)\n",
            (cur > before) ? "CONTINUED — re-issue is transparent, Play Next is buildable"
                           : "RESTARTED/STOPPED — Play Next must not re-issue mid-track",
            before, cur);
        wd_arm(8); cinder_audio_shutdown(); wd_disarm();
        _exit(0);
    }
    if (argc > 1 && std::strcmp(argv[1], "--pump") == 0) {
        // Same end-to-end playback test as --play, but with the pst::core::Framework STARTED and
        // PUMPED. --play proved the calls fail with the framework dead; if this passes, the dead
        // event loop is the root cause of "playback does nothing" and the fix goes in cinder-home.
        // The play test runs INSIDE StartForApplication's job so it executes with the framework
        // fully up, exactly like Sony's own apps.
        if (argc < 3) { clog_("pump: need at least one absolute media path"); return 1; }
        g_pump_argc = argc; g_pump_argv = argv;
        clog_("pump: Framework::GetReference() …");
        pst::core::Framework& fw = pst::core::Framework::GetReference();
        std::fprintf(stderr, "[cinder-probe] pump: got Framework=%p BinderLastError=%d\n",
                     (void*)&fw, pst::core::Framework::GetBinderLastError());
        // StartForApplication brings the framework up and RETURNS (the std::function is the
        // finish-job — cf. GetFinishJobFunc()); it is not a main loop. Driving the loop is
        // Pump()'s job, which is exactly what nothing in Cinder does today.
        clog_("pump: StartForApplication(finish_job, true) …");
        int sr = fw.StartForApplication(std::function<void()>(&pump_finish), true);
        std::fprintf(stderr, "[cinder-probe] pump: StartForApplication returned %d\n", sr);
        pump_job();
        _exit(0);
    }
    if (argc > 1 && std::strcmp(argv[1], "--repeatsweep") == 0) {
        if (argc < 3) { clog_("repeatsweep: need a media path (>20 s), optional single value"); return 1; }
        g_pump_argc = argc; g_pump_argv = argv;
        pst::core::Framework& fw = pst::core::Framework::GetReference();
        int sr = fw.StartForApplication(std::function<void()>(&pump_finish), true);
        std::fprintf(stderr, "[cinder-probe] repeatsweep: StartForApplication returned %d\n", sr);
        repeatsweep_job();
        _exit(0);
    }
    if (argc > 1 && std::strcmp(argv[1], "--transport") == 0) {
        // Phase-3 playback unknowns (play-by-index, seek origin, repeat-one, queue end). Same
        // framework-first shape as --pump — see transport_job.
        if (argc < 4) { clog_("transport: need TWO absolute media paths (>70 s each is ideal)"); return 1; }
        g_pump_argc = argc; g_pump_argv = argv;
        clog_("transport: Framework::StartForApplication(finish_job, true) …");
        pst::core::Framework& fw = pst::core::Framework::GetReference();
        int sr = fw.StartForApplication(std::function<void()>(&pump_finish), true);
        std::fprintf(stderr, "[cinder-probe] transport: StartForApplication returned %d\n", sr);
        transport_job();
        _exit(0);
    }
    if (argc > 1 && std::strcmp(argv[1], "--play") == 0) {
        // END-TO-END PLAYBACK TEST — the one thing qemu could never prove. Connects PlayerService
        // as an EXTRA client (own controller name; the service is multi-client by design — Sony's
        // own apps + scrobbler coexist) and hands it a real NodeTrackSequence built from the paths
        // on the command line. If audio comes out, the whole RE'd chain (JSON → Node →
        // NodeTrackSequence → SetTrackSequence → ChangePlayState) is verified without a flash and
        // without touching the running Home app — whose 1 Hz now-playing poll should visibly pick
        // the track up, which tests THAT path for free.
        //   --play <abs-path> [more paths…]     starts at the first path
        if (argc < 3) { clog_("play: need at least one absolute media path"); return 1; }
        install_diagnostics();
        clog_("play: cinder_audio_init(\"cinderprobe\") (PlayerService connect) …");
        wd_arm(12);
        int ai = cinder_audio_init("cinderprobe");
        wd_disarm();
        std::fprintf(stderr, "[cinder-probe] play: audio_init returned %d\n", ai);
        if (ai != 0) return 1;
        // Registration is ASYNC: the service ACKs the Connect on its own time, and calls made
        // before IsConnected flips are rejected (that was the entire first failure: rc -3 from
        // SetTrackSequence ~0 ms after Connect). Wait up to 5 s and say what happened.
        int waited = 0;
        while (!cinder_audio_is_connected() && waited < 50) { usleep(100000); ++waited; }
        std::fprintf(stderr, "[cinder-probe] play: IsConnected=%d after %d ms\n",
                     cinder_audio_is_connected(), waited * 100);
        clog_("play: SetTrackSequence + ChangePlayState(Play) …");
        wd_arm(15);
        int pr = cinder_audio_play_tracks(
            const_cast<const char* const*>(argv + 2), argc - 2, 0);
        wd_disarm();
        std::fprintf(stderr, "[cinder-probe] play: play_tracks returned %d\n", pr);
        // Poll ~6 s: URI non-empty proves the sequence was accepted; listener events + position
        // prove the RE'd PlayEventListener vtable is right (or dangerously wrong — watch for a
        // crash here); the raw dump gives bytes for further offset RE.
        char uri[512];
        for (int i = 1; i <= 6; ++i) {
            sleep(1);
            int cur = -1, tot = -1;
            cinder_audio_position(&cur, &tot);
            wd_arm(8);
            int n = cinder_audio_current_uri(uri, sizeof uri);
            wd_disarm();
            std::fprintf(stderr,
                         "[cinder-probe] play: t+%ds events=%u pos=%d/%d uri(%d)=%s\n",
                         i, cinder_audio_listener_events(), cur, tot, n, n > 0 ? uri : "(none)");
            std::fflush(stderr);
        }
        char dump[4096];
        wd_arm(8);
        if (cinder_audio_dump_status(dump, sizeof dump) > 0) std::fprintf(stderr, "%s", dump);
        wd_disarm();
        clog_("play: DONE — is audio playing? (left playing on purpose; pause from the UI)");
        std::fflush(stderr);
        // _exit, not return: static teardown (g_ctrl's deleter lives in Sony's lib) jumps through
        // a stale vtable and SIGSEGVs AFTER all results are printed. A diagnostic has nothing to
        // gain from running that teardown; the OS reclaims everything.
        _exit(pr == 0 ? 0 : 1);
    }
    if (argc > 1 && std::strcmp(argv[1], "--art") == 0) {
        // Album-art pipeline test. The art path only runs on a track change, so on a device that
        // has not played anything it leaves no trace in the log at all — this forces it.
        install_diagnostics();
        // ORDER MATTERS: cinder_db_open stores into the renderer's state and returns -2 if the
        // renderer isn't up yet.
        wd_arm(20); cinder_render_init(); wd_disarm();
        wd_arm(40); cinder_db_open("/db/MTPDB.dat"); wd_disarm();
        long long oid = argc > 2 ? std::atoll(argv[2]) : 0;
        wd_arm(30);
        int ar = cinder_art_probe(oid);
        wd_disarm();
        std::fprintf(stderr, "[cinder-probe] art: returned %d\n", ar);
        cinder_render_shutdown();
        return ar;
    }
    if (argc > 1 && std::strcmp(argv[1], "--artcache") == 0) {
        // Exercise the background cover-cache builder for N seconds (default 60) and report what
        // it managed. Standalone: it writes only /db/cinder/artcache, which the running Home app
        // also reads — a partially built cache is a valid cache, so this is safe to run live.
        int secs = argc > 2 ? std::atoi(argv[2]) : 60;
        install_diagnostics();
        wd_arm(20); cinder_render_init(); wd_disarm();
        wd_arm(60);
        int rc = cinder_db_open("/db/MTPDB.dat");   // starts the builder thread
        wd_disarm();
        if (rc != 0) { clog_("artcache: db_open FAILED"); return 1; }
        std::fprintf(stderr, "[cinder-probe] artcache: letting the builder run %d s …\n", secs);
        std::fflush(stderr);
        for (int i = 0; i < secs; ++i) { wd_arm(8); cinder_render_tick(); wd_disarm(); sleep(1); }
        clog_("artcache: DONE (count the files in /db/cinder/artcache)");
        return 0;
    }
    if (argc > 1 && std::strcmp(argv[1], "--bench") == 0) {
        // Frame-time bench, in isolation (no easel lifecycle). "Scrolling is choppy" can be a slow
        // rasterizer, a slow present, or a loop that just isn't repainting — this separates them.
        install_diagnostics();
        wd_arm(20);
        int br = cinder_render_init();
        wd_disarm();
        if (br != 0) { clog_("bench: render init FAILED"); return 1; }
        // A real library makes the rasterizer do real work (rows of text + art blocks) instead of
        // an empty list. MUST come after render_init — cinder_db_open stores into the renderer's
        // state and returns -2 if it isn't up, which silently benched an empty screen.
        wd_arm(40);
        int bdb = cinder_db_open("/db/MTPDB.dat");
        wd_disarm();
        if (bdb != 0) { clog_("bench: db_open FAILED — numbers would be for an empty list"); return 1; }
        clog_("bench: 300 frames scrolling the library …");
        wd_arm(60);
        cinder_render_bench(300, 3);
        wd_disarm();
        cinder_render_shutdown();
        clog_("bench: DONE");
        return 0;
    }
    clog_("start — isolating the suspect init calls (no easel lifecycle, no boot impact)");
    install_diagnostics();

    clog_("[1/4] cinder_render_init (open /dev/graphics/fb0) …");
    wd_arm(10);
    int r = cinder_render_init();
    wd_disarm();
    clog_(r == 0 ? "[1/4] render init OK" : "[1/4] render init FAILED (returned <0) — continuing");

    clog_("[2/4] cinder_db_open(/db/MTPDB.dat) + build library (slow on a big DB, not hung) …");
    wd_arm(40);
    int db = cinder_db_open("/db/MTPDB.dat");
    wd_disarm();
    std::fprintf(stderr, "[cinder-probe] [2/4] db_open returned %d\n", db); std::fflush(stderr);

    clog_("[3/4] cinder_audio_init(\"cinder\") (PlayerService connect — prime hang suspect) …");
    wd_arm(12);
    int au = cinder_audio_init("cinder");
    wd_disarm();
    std::fprintf(stderr, "[cinder-probe] [3/4] audio_init returned %d\n", au); std::fflush(stderr);

    clog_("[4/4] render + now-playing poll loop (6s) …");
    char uri[1024];
    for (int i = 0; i < 60; ++i) {
        wd_arm(8);
        cinder_render_tick();
        int n = cinder_audio_current_uri(uri, sizeof uri);
        wd_disarm();
        if (i == 0 || i == 30) {
            std::fprintf(stderr, "[cinder-probe] poll[%d]: current_uri len=%d uri='%s'\n",
                         i, n, n > 0 ? uri : "");
            std::fflush(stderr);
        }
        usleep(100000);
    }

    cinder_render_shutdown();
    clog_("DONE — every call returned with no hang. The hang is NOT in these calls.");
    return 0;
}
